use super::*;
use std::path::{Path,PathBuf};
use std::os::unix::fs::{OpenOptionsExt,PermissionsExt};
use rustpush::{Attachment,MMCSFile,MessagePart,IndexedMessagePart,MessageParts};

const MAX_FILE_SIZE:u64=20*1024*1024;
const MAX_INCOMING_TOTAL:u64=40*1024*1024;
const MAX_FILES:usize=5;

pub struct Outgoing { pub to:String, pub text:String, pub from:Option<String>, pub files:Vec<PathBuf> }

pub fn parse_send(args:&[String]) -> Result<Outgoing,Error> {
    let mut i=0; let mut from=None; let mut files=Vec::new();
    while i<args.len() {
        match args[i].as_str() {
            "--from" => {from=Some(args.get(i+1).ok_or("Missing --from address")?.clone());i+=2;},
            "--file" => {let path=PathBuf::from(args.get(i+1).ok_or("Missing --file path")?); files.push(if path.is_absolute(){path}else{std::env::current_dir()?.join(path)});i+=2;},
            "--" => {i+=1;break;},
            _=>break,
        }
    }
    if files.len()>MAX_FILES {return Err("Too many attachments (maximum 5)".into());}
    if args.len()<i+1 || args.len()>i+2 {return Err("Usage: imessage send [--from ADDRESS] [--file PATH ...] RECIPIENT [TEXT]".into());}
    let to=recipient(&args[i])?;
    let text=args.get(i+1).cloned().unwrap_or_default();
    if text.is_empty() && files.is_empty() {return Err("Provide text or at least one file".into());}
    Ok(Outgoing {to,text,from,files})
}

fn mime_uti(path:&Path) -> (&'static str,&'static str) {
    match path.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg"|"jpeg"=>("image/jpeg","public.jpeg"),
        "png"=>("image/png","public.png"),
        "gif"=>("image/gif","com.compuserve.gif"),
        "heic"=>("image/heic","public.heic"),
        "webp"=>("image/webp","org.webmproject.webp"),
        "pdf"=>("application/pdf","com.adobe.pdf"),
        "vcf"=>("text/vcard","public.vcard"),
        "txt"=>("text/plain","public.plain-text"),
        "mp4"=>("video/mp4","public.mpeg-4"),
        "mov"=>("video/quicktime","com.apple.quicktime-movie"),
        "m4a"=>("audio/mp4","public.mpeg-4-audio"),
        "mp3"=>("audio/mpeg","public.mp3"),
        _=>("application/octet-stream","public.data")
    }
}

pub fn validate_file(path:&Path)->Result<(String,u64),Error>{
    let meta=fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {return Err("Attachments must be regular files, not symlinks or devices".into());}
    if meta.len()==0 || meta.len()>MAX_FILE_SIZE {return Err("Attachment must be between 1 byte and 20 MiB".into());}
    let name=path.file_name().and_then(|s|s.to_str()).ok_or("Invalid attachment filename")?;
    if name.contains('\n') || name.contains('\r') {return Err("Invalid attachment filename".into());}
    Ok((name.to_string(),meta.len()))
}

pub async fn prepare_outgoing(client:&IMClient, outgoing:&Outgoing)->Result<NormalMessage,Error>{
    let mut normal=NormalMessage::new(outgoing.text.clone(),MessageType::IMessage);
    if outgoing.text.is_empty(){normal.parts=MessageParts(vec![]);}
    for path in &outgoing.files {
        let (name,_)=validate_file(path)?;
        let (mime,uti)=mime_uti(path);
        let mut file=fs::File::open(path)?;
        let prepared=MMCSFile::prepare_put(&mut file).await?;
        let file=fs::File::open(path)?;
        let attachment=Attachment::new_mmcs(&client.conn,&prepared,file,mime,uti,&name,|_,_|{}).await?;
        normal.parts.0.push(IndexedMessagePart {part:MessagePart::Attachment(attachment),idx:None,ext:None});
    }
    Ok(normal)
}

pub fn incoming_attachments(normal:&NormalMessage)->Vec<&Attachment>{
    normal.parts.0.iter().filter_map(|p|if let MessagePart::Attachment(a)=&p.part {Some(a)} else {None}).collect()
}

pub async fn download_to_private(client:&IMClient,attachment:&Attachment,dir:&Path)->Result<PathBuf,Error>{
    if attachment.get_size()==0 || attachment.get_size() as u64>MAX_FILE_SIZE {return Err("Incoming attachment too large or empty".into());}
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir,fs::Permissions::from_mode(0o700))?;
    let filename=Path::new(&attachment.name).file_name().and_then(|s|s.to_str()).unwrap_or("attachment");
    let safe:String=filename.chars().filter(|c|c.is_ascii_alphanumeric() || matches!(c,'.'|'_'|'-')).take(96).collect();
    let path=dir.join(format!("{}-{}",Uuid::new_v4(),if safe.is_empty(){"attachment"}else{&safe}));
    let mut f=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
    let result=attachment.get_attachment(&client.conn,&mut f,|_,_|{}).await;
    if let Err(e)=result {drop(f);let _=fs::remove_file(&path);return Err(e.into());}
    f.sync_all()?;
    Ok(path)
}

pub fn total_size(attachments:&[&Attachment])->Result<(),Error>{
    if attachments.len()>MAX_FILES {return Err("Too many attachments".into());}
    let total=attachments.iter().try_fold(0u64,|sum,a|sum.checked_add(a.get_size() as u64).ok_or("Size overflow"))?;
    if total>MAX_INCOMING_TOTAL {return Err("Total attachments exceed 40 MiB".into());}
    Ok(())
}

#[test]
fn attachment_cli_parser_supports_text_files_and_sender(){
    let values=["--from","spam@example.com","--file","/tmp/a.jpg","--file","/tmp/b.pdf","someone@example.com","hello"].map(str::to_owned);
    let outgoing=parse_send(&values).unwrap();
    assert_eq!(outgoing.to,"mailto:someone@example.com");
    assert_eq!(outgoing.from.as_deref(),Some("spam@example.com"));
    assert_eq!(outgoing.files.len(),2);
    assert_eq!(outgoing.text,"hello");
    assert_eq!(parse_send(&["someone@example.com".into(),"hello".into()]).unwrap().files.len(),0);
    assert!(parse_send(&["someone@example.com".into()]).is_err());
    assert!(parse_send(&["--file".into(),"/tmp/a.jpg".into(),"someone@example.com".into()]).is_ok());
}
#[test]
fn attachment_types_match_filename(){
    assert_eq!(mime_uti(Path::new("image.JPEG")),("image/jpeg","public.jpeg"));
    assert_eq!(mime_uti(Path::new("report.pdf")),("application/pdf","com.adobe.pdf"));
    assert_eq!(mime_uti(Path::new("unknown.bin")),("application/octet-stream","public.data"));
}

#[test]
fn vcard_attachment_type(){assert_eq!(mime_uti(Path::new("Jarvis.vcf")),("text/vcard","public.vcard"));}

#[test]
fn relative_attachment_is_resolved_before_state_directory_change(){
    let args=["--file","photo.jpg","someone@example.com"].map(str::to_owned);
    let parsed=parse_send(&args).unwrap();
    assert_eq!(parsed.files[0], std::env::current_dir().unwrap().join("photo.jpg"));
}
