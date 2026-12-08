//! Experimental direct Linux client. No Mac relay and no remote anisette provider.
use std::{fs, io::{self, Write, IsTerminal}, path::Path, sync::{Arc, Mutex}};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Serialize, Deserialize};
use uuid::Uuid;
use rustpush::{APSConnectionResource, APSState, IDSUser, IDSNGMIdentity, IMClient,
    OSConfig, macos::{MacOSConfig, HardwareConfig}, MADRID_SERVICE, register,
    authenticate_apple, login_apple_delegates, LoginDelegate, ConversationData,
    MessageInst, Message, NormalMessage, MessageType};
use keystore::{init_keystore, software::{SoftwareKeystore, NoEncryptor}};
use icloud_auth::AppleAccount;
use omnisette::{AnisetteClient, AnisetteProvider, AnisetteError};

struct LocalMacAnisette { project: std::path::PathBuf }
impl AnisetteProvider for LocalMacAnisette {
    async fn get_anisette_headers(&mut self) -> Result<std::collections::HashMap<String,String>,AnisetteError> {
        let output=tokio::time::timeout(std::time::Duration::from_secs(45),
            tokio::process::Command::new(std::env::var_os("IMESSAGE_PROVIDER_PYTHON").ok_or_else(|| AnisetteError::InvalidArgument("Run imessage setup first".into()))?)
                .arg(self.project.join("tools/macadi-provider.py")).arg("headers")
                .kill_on_drop(true).output()).await
            .map_err(|_| AnisetteError::InvalidArgument("Local Mac ADI timed out".into()))??;
        if !output.status.success() {
            return Err(AnisetteError::InvalidArgument("Local Mac ADI failed; run the provisioning check".into()));
        }
        Ok(serde_json::from_slice(&output.stdout)?)
    }
}

mod attachments;
mod device;
mod send_completion;

type Error = Box<dyn std::error::Error + Send + Sync>;
#[derive(Serialize, Deserialize, Clone)]
struct SavedState { push: APSState, users: Vec<IDSUser>, identity: IDSNGMIdentity }

fn auth_info(config: &MacOSConfig, push: &APSState) -> rustpush::LoginClientInfo {
    config.get_gsa_config(push,true)
}

fn save<T: Serialize>(path: &str, value: &T) -> Result<(), Error> {
    let tmp = format!("{path}.{}.tmp", Uuid::new_v4());
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    plist::to_writer_binary(&mut f, value)?;
    f.sync_all()?;
    fs::rename(tmp, path)?;
    Ok(())
}
fn read<T: serde::de::DeserializeOwned>(path: &str) -> Result<Option<T>, Error> {
    if !Path::new(path).exists() { return Ok(None); }
    Ok(Some(plist::from_file(path)?))
}
fn prompt(label: &str) -> String {
    print!("{label}"); io::stdout().flush().expect("stdout");
    let mut s=String::new(); io::stdin().read_line(&mut s).expect("stdin");
    s.trim().to_owned()
}
fn account_email(value: &str) -> String {
    value.trim().to_lowercase()
}
fn parse_credentials(value: &str) -> Result<(String, zeroize::Zeroizing<String>), Error> {
    let mut lines=value.lines();
    let email=account_email(lines.next().ok_or("Credentials file needs email and password lines")?);
    let password=lines.next().ok_or("Credentials file needs a password on line 2")?;
    if !email.contains('@') || password.is_empty() { return Err("Credentials file has an empty password or invalid email".into()); }
    Ok((email,zeroize::Zeroizing::new(password.to_owned())))
}
fn login_credentials() -> Result<(String, zeroize::Zeroizing<String>), Error> {
    let path=std::env::var_os("IMESSAGE_CREDENTIALS_FILE").map(std::path::PathBuf::from)
        ;
    if let Some(path)=path {
        if path.exists() {
            if fs::metadata(&path)?.permissions().mode() & 0o077 != 0 {
                return Err("Credentials file must be private: chmod 600 on the configured credentials file".into());
            }
            let text=zeroize::Zeroizing::new(fs::read_to_string(path)?);
            println!("Using saved login credentials.");
            return parse_credentials(&text);
        }
        if std::env::var_os("IMESSAGE_CREDENTIALS_FILE").is_some() { return Err("Configured credentials file does not exist".into()); }
    }
    Ok((account_email(&prompt("Apple Account email: ")),zeroize::Zeroizing::new(rpassword::prompt_password("Password (hidden, not saved): ")?)))
}
fn select_sender<'a>(handles: &'a [String], requested: Option<&str>) -> Result<&'a String,Error> {
    match requested {
        Some(value) => {
            let normalized=recipient(value)?;
            handles.iter().find(|h| h.eq_ignore_ascii_case(&normalized))
                .ok_or_else(|| "Sender is not registered on this Apple account; run imessage handles".into())
        },
        None => handles.first().ok_or_else(|| "No registered sending handle".into()),
    }
}

#[test]
fn sender_must_belong_to_account_and_credentials_preserve_password() {
    let handles=vec!["mailto:first@example.com".to_string(),"mailto:spam@example.com".to_string()];
    assert_eq!(select_sender(&handles,Some("SPAM@example.com")).unwrap(),&handles[1]);
    assert!(select_sender(&handles,Some("stranger@example.com")).is_err());
    let (email,password)=parse_credentials(" User@Example.com\r\n pass word \r\n").unwrap();
    assert_eq!(email,"user@example.com");
    assert_eq!(password.as_str()," pass word ");
    assert!(parse_credentials("user@example.com\n").is_err());
}

#[test]
fn account_email_is_canonical_before_srp() {
    assert_eq!(account_email(" User@Example.com \n"), "user@example.com");
    assert_eq!(account_email("user@example.com"), "user@example.com");
}
fn normalize_verification_code(value: &str) -> Option<String> {
    let code:String=value.chars().filter(|c| !c.is_whitespace()).collect();
    (code.len()==6 && code.bytes().all(|c| c.is_ascii_digit())).then_some(code)
}

#[test]
fn verification_code_accepts_display_spacing() {
    assert_eq!(normalize_verification_code("123 456"),Some("123456".into()));
    assert_eq!(normalize_verification_code("123\u{00a0}456"),Some("123456".into()));
    assert_eq!(normalize_verification_code("123456"),Some("123456".into()));
    assert_eq!(normalize_verification_code("12345"),None);
    assert_eq!(normalize_verification_code("123x56"),None);
}

fn verification_code() -> String {
    loop {
        let input=rpassword::prompt_password("Verification code (hidden; spaces allowed): ").expect("Read verification code");
        if let Some(code)=normalize_verification_code(&input) { return code; }
        println!("Enter the six digits shown by Apple.");
    }
}
fn recipient(value: &str) -> Result<String, Error> {
    let value = value.trim();
    let value = value.strip_prefix("mailto:").or_else(|| value.strip_prefix("tel:")).unwrap_or(value);
    if value.contains('@') && !value.chars().any(char::is_whitespace) && !value.contains(':') {
        return Ok(format!("mailto:{value}"));
    }
    let compact:String=value.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '(' | ')' | '.')).collect();
    let number=if let Some(digits)=compact.strip_prefix('+') {
        if !(7..=15).contains(&digits.len()) || digits.starts_with('0') || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return Err("Invalid international phone number; use + followed by country code and number".into());
        }
        compact
    } else if compact.bytes().all(|c| c.is_ascii_digit()) && compact.len()==10 {
        format!("+1{compact}")
    } else if compact.len()==11 && compact.starts_with('1') && compact.bytes().all(|c| c.is_ascii_digit()) {
        format!("+{compact}")
    } else {
        return Err("Use an email, a ten-digit US/Canada number, or +countrycode and number. Quote numbers containing spaces or parentheses.".into());
    };
    Ok(format!("tel:{number}"))
}

#[test]
fn recipient_normalizes_phone_formats() {
    for input in ["2025550123", "202-555-0123", "(202) 555-0123", "+1 202-555-0123", "12025550123", "tel:+12025550123"] {
        assert_eq!(recipient(input).unwrap(), "tel:+12025550123");
    }
    assert_eq!(recipient("+44 20 7946 0123").unwrap(), "tel:+442079460123");
    assert_eq!(recipient("test@example.com").unwrap(), "mailto:test@example.com");
    for input in ["+1", "12345", "2025550123ext1", "++12025550123", "+012345678", "+1234567890123456"] {
        assert!(recipient(input).is_err(), "accepted {input}");
    }
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("imessage: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Error> {
    // Transitive dependencies enable multiple Rustls providers. Select one
    // explicitly before the APNs TLS client is constructed.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("help");
    if cmd == "help" || cmd == "--help" {
        println!("Experimental direct iMessage CLI\nCommands: validate | connect | auth-check | login-probe EMAIL | login | handles | send [--from ADDRESS] [--file PATH ...] RECIPIENT [TEXT] | receive\nLogin prompts for your own Apple Account. IMESSAGE_CREDENTIALS_FILE explicitly opts into a private credentials file. Verification codes stay interactive.\nUse handles to list your registered sender/receiver addresses. Receive listens on all registered addresses.");
        return Ok(());
    }
    if !["validate","connect","auth-check","login-probe","login","handles","send","receive","unregister","init-hardware","init-device"].contains(&cmd) { return Err("Unknown command; use --help".into()); }
    if cmd == "unregister" && args.len() != 2 { return Err("unregister takes no arguments".into()); }
    if cmd == "login-probe" && args.len()!=3 { return Err("Usage: imessage-direct login-probe EMAIL (no password is used)".into()); }
    let outgoing = if cmd == "send" { Some(attachments::parse_send(&args[2..])?) } else { None };
    if cmd == "login" && !io::stdin().is_terminal() { return Err("Run login in your own terminal so credentials stay out of automation logs".into()); }
    // Resolve user paths before switching into private account storage.
    let import = if cmd == "init-hardware" {
        let file = args.get(2).ok_or("Usage: init-hardware FILE [MACOS_VERSION]")?;
        Some(fs::read_to_string(file)?)
    } else { None };
    let root = std::env::var_os("IMESSAGE_STATE_DIR").ok_or("Use the imessage launcher to select private account storage")?;
    fs::create_dir_all(&root)?; fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    let root=fs::canonicalize(root)?;
    let project=root.parent().ok_or("State directory has no project parent")?.to_path_buf();
    let project=std::env::var_os("IMESSAGE_PROJECT_DIR").map(std::path::PathBuf::from).unwrap_or(project);
    std::env::set_current_dir(&root)?;
    if cmd == "init-device" {
        if read::<MacOSConfig>("hardware.plist")?.is_some() {
            println!("Using the existing device identity; no identifiers changed.");
        } else {
            // Never mint an unrelated identity alongside an existing account or ADI store.
            if ["account.plist", "push.plist", "keystore.plist", "macadi"].iter().any(|p| Path::new(p).exists()) {
                return Err("This profile has existing authentication state but no device identity; restore its hardware.plist or select a fresh --profile".into());
            }
            let config = device::generate()?;
            save("hardware.plist", &config)?;
            println!("Generated and saved a new software device identity locally. No Mac or hardware export used.");
        }
        return Ok(());
    }
    if let Some(export) = import {
        let raw = STANDARD.decode(export.trim()).map_err(|_| "Hardware export must be base64-encoded JSON")?;
        let metadata: serde_json::Value = serde_json::from_slice(&raw)?;
        let inner: HardwareConfig = serde_json::from_slice(&raw)?;
        if inner.product_name.is_empty() || inner.platform_serial_number.is_empty() || inner.board_id.is_empty()
            || inner.os_build_num.is_empty() || inner.mlb.is_empty() || inner.rom.is_empty()
            || Uuid::parse_str(&inner.platform_uuid).is_err() || Uuid::parse_str(&inner.root_disk_uuid).is_err() {
            return Err("Hardware export has missing or invalid identifiers; export it again from your Mac".into());
        }
        if let Some(existing) = read::<MacOSConfig>("hardware.plist")? {
            if serde_json::to_value(&existing.inner)? != serde_json::to_value(&inner)? {
                return Err("This profile already belongs to different hardware; select a new --profile".into());
            }
            println!("Existing hardware configuration matches; continuing setup.");
            return Ok(());
        }
        let version = args.get(3).map(String::as_str).or_else(|| metadata.get("os_version").and_then(|v| v.as_str()))
            .ok_or("Older hardware export: add --macos-version with the source Mac's macOS version to setup")?;
        if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return Err("Invalid macOS version".into());
        }
        let device_id = Uuid::new_v4().to_string();
        let config = MacOSConfig { inner, version:version.into(), protocol_version:1660,
            udid:Some(device_id.clone()), device_id,
            icloud_ua:"com.apple.iCloudHelper/282 CFNetwork/1408.0.4 Darwin/22.5.0".into(),
            aoskit_version:"com.apple.AOSKit/282 (com.apple.accountsd/113)".into() };
        save("hardware.plist", &config)?;
        println!("Hardware imported locally. No account signed in and no message sent.");
        return Ok(());
    }
    let config: MacOSConfig = match read("hardware.plist")? {
        Some(c) => c,
        None => return Err("Device identity is not configured; run imessage setup".into()),
    };
    let config = Arc::new(config);
    if cmd == "validate" {
        let bytes=config.generate_validation_data().await?;
        println!("Linux validation handshake completed: {} bytes. IDS acceptance is not yet established.",bytes.len());
        return Ok(());
    }
    if cmd == "auth-check" {
        let provider=LocalMacAnisette { project:project.clone() };
        AnisetteClient::new(provider).get_headers().await?;
        println!("Local authentication-header generation passed. No account password used; push activation and account login were not tested.");
        return Ok(());
    }
    let saved: Option<SavedState> = read("account.plist")?;
    if !["login","connect","auth-check","login-probe"].contains(&cmd) && saved.is_none() { return Err("Run login first".into()); }
    init_keystore(SoftwareKeystore { state: read("keystore.plist")?.unwrap_or_default(),
        update_state:Box::new(|state| save("keystore.plist",state).expect("Persist keystore")), encryptor:NoEncryptor });
    if cmd == "unregister" {
        let state = saved.as_ref().ok_or("No saved account to unregister")?;
        if state.users.is_empty() { return Err("Saved account has no authenticated users; credentials retained".into()); }
        println!("Unregistering this profile's iMessage device with Apple...");
        let mut corroborated = false;
        tokio::time::timeout(std::time::Duration::from_secs(90), async {
            for user in &state.users { corroborated |= user.unregister_device(config.as_ref(), &state.push).await?; }
            Ok::<(), rustpush::PushError>(())
        }).await.map_err(|_| "Device unregistration timed out; credentials retained. Retry imessage logout.")??;
        if corroborated {
            println!("Verified this device is absent from Apple's iMessage registration list.");
        } else {
            println!("Apple accepted the deregistration request; this device was not listed in the account's device directory, so removal could not be corroborated.");
        }
        return Ok(());
    }
    println!("Connecting directly to Apple push service...");
    let push = saved.as_ref().map(|s| s.push.clone()).or(read("push.plist")?);
    let (connection,error)=APSConnectionResource::new(config.clone(),push).await;
    if let Some(e)=error { return Err(e.into()); }
    save("push.plist", &*connection.state.read().await)?;
    if cmd == "connect" { println!("Apple push connection established; no account registration or message sent."); return Ok(()); }
    if cmd == "login-probe" {
        let info=auth_info(&config,&*connection.state.read().await);
        let provider=LocalMacAnisette { project:project.clone() };
        let mut anisette=AnisetteClient::new(provider);
        anisette.get_headers().await?;
        let account=AppleAccount::new_with_anisette(info,Arc::new(tokio::sync::Mutex::new(anisette)),None,Box::new(|_|{}))?;
        account.probe_login_init(&account_email(&args[2])).await?;
        println!("Apple accepted SRP init and returned a challenge. No password or credential proof was submitted; login is not yet complete.");
        return Ok(());
    }
    let mut subscription=connection.messages_cont.subscribe();
    let (mut users,identity)=if let Some(s)=saved { (s.users,s.identity) } else {
        let info=auth_info(&config,&*connection.state.read().await);
        let provider=LocalMacAnisette { project:project.clone() };
        let anisette=Arc::new(tokio::sync::Mutex::new(AnisetteClient::new(provider)));
        // Finish helper provisioning before asking the user for credentials.
        anisette.lock().await.get_headers().await?;
        let (username,mut password)=login_credentials()?;
        let hash=openssl::sha::sha256(password.as_bytes()).to_vec();
        use zeroize::Zeroize; password.zeroize();
        let credentials=zeroize::Zeroizing::new(hash);
        let account=AppleAccount::login(|| (username.clone(),credentials.to_vec()),
            verification_code,info,anisette).await?;
        let delegates=login_apple_delegates(&account,None,config.as_ref(),&[LoginDelegate::IDS]).await?;
        let user=authenticate_apple(delegates.ids.ok_or("Missing IDS authentication delegate")?,config.as_ref()).await?;
        (vec![user],IDSNGMIdentity::new()?)
    };
    let services=&[&MADRID_SERVICE][..];
    if users.iter().any(|u| u.registration.is_empty()) {
        // Keep authenticated IDS credentials if registration fails, so a protocol
        // fix can retry registration without asking for the account password again.
        save("account.plist", &SavedState { push:connection.state.read().await.clone(),
            users:users.clone(), identity:identity.clone() })?;
        println!("Registering messaging identity directly with Apple...");
        register(config.as_ref(),&*connection.state.read().await,services,&mut users,&identity).await?;
    }
    let shared=Arc::new(Mutex::new(SavedState { push:connection.state.read().await.clone(),users:users.clone(),identity:identity.clone() }));
    save("account.plist",&*shared.lock().unwrap())?;
    if cmd == "login" { println!("Messaging identity registered. No message sent."); return Ok(()); }
    let update=shared.clone();
    let client=Arc::new(IMClient::new(connection.clone(),users,identity,services,"id-cache.plist".into(),config.clone(),Box::new(move |users| {
        let mut s=update.lock().unwrap(); s.users=users; save("account.plist",&*s).expect("Persist account");
    })).await);
    let handles=client.identity.get_handles().await;
    if cmd == "handles" { for h in handles { println!("{h}"); } return Ok(()); }
    if let Some(outgoing)=outgoing {
        let from=select_sender(&handles,outgoing.from.as_deref())?;
        let normal=attachments::prepare_outgoing(&client,&outgoing).await?;
        let recipient = outgoing.to.clone();
        let mut message=MessageInst::new(ConversationData {participants:vec![outgoing.to],cv_name:None,sender_guid:Some(Uuid::new_v4().to_string()),after_guid:None},from,Message::Message(normal));
        let job=client.send(&mut message).await?;
        send_completion::finish(job.process, job.handle,
            |target| target.participant.eq_ignore_ascii_case(&recipient),
            std::time::Duration::from_secs(90)).await?;
        println!("Apple push accepted the message for a recipient device. This is not a delivery/read receipt.");
        return Ok(());
    }
    println!("Listening for incoming messages; Ctrl-C stops. Message content appears only in this terminal.");
    loop { tokio::select! {
        _=tokio::signal::ctrl_c()=>break,
        incoming=subscription.recv()=>{
            if let Some(message)=client.handle(incoming?).await? { println!("{}",serde_json::to_string(&message)?); }
        }
    }}
    Ok(())
}
