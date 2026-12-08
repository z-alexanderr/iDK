//! Locally generated, persistent emulator identities. No host hardware is read.
use super::{Error, HardwareConfig, MacOSConfig};
use rand::{Rng, RngCore, rngs::OsRng};
use uuid::Uuid;

fn random_identifier(length: usize) -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut rng = OsRng;
    (0..length).map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char).collect()
}

pub fn generate() -> Result<MacOSConfig, Error> {
    let mut address = [0u8; 6];
    OsRng.fill_bytes(&mut address);
    // Locally administered unicast address, never copied from a host interface.
    address[0] = (address[0] | 0x02) & 0xfe;
    let mut hardware = HardwareConfig {
        // Public model constants; every device-specific identifier below is fresh.
        product_name: "MacBookAir8,1".into(),
        board_id: "Mac-827FAC58A8FDFA22".into(),
        os_build_num: "22C65".into(),
        io_mac_address: address,
        rom: address.to_vec(),
        platform_serial_number: format!("C02{}", random_identifier(9)),
        mlb: random_identifier(17),
        platform_uuid: Uuid::new_v4().to_string().to_uppercase(),
        root_disk_uuid: Uuid::new_v4().to_string().to_uppercase(),
        platform_serial_number_enc: vec![], platform_uuid_enc: vec![],
        root_disk_uuid_enc: vec![], rom_enc: vec![], mlb_enc: vec![],
    };
    // The Linux emulator computes these fields locally using its existing XNU
    // encoding implementation. Empty fields must not masquerade as ready state.
    open_absinthe::nac::enrich_missing_enc_fields(&mut hardware)?;
    if [&hardware.platform_serial_number_enc, &hardware.platform_uuid_enc,
        &hardware.root_disk_uuid_enc, &hardware.rom_enc, &hardware.mlb_enc]
        .iter().any(|field| field.is_empty()) {
        return Err("This build cannot encode a generated device identity on this platform".into());
    }
    let device_id = Uuid::new_v4().to_string();
    Ok(MacOSConfig { inner: hardware, version: "13.1".into(), protocol_version: 1660,
        udid: Some(device_id.clone()), device_id,
        icloud_ua: "com.apple.iCloudHelper/282 CFNetwork/1408.0.4 Darwin/22.5.0".into(),
        aoskit_version: "com.apple.AOSKit/282 (com.apple.accountsd/113)".into() })
}

#[test]
fn generated_devices_are_independent_and_complete() {
    let a = generate().unwrap();
    let b = generate().unwrap();
    assert_ne!(a.device_id, b.device_id);
    assert_ne!(a.inner.platform_uuid, b.inner.platform_uuid);
    assert_ne!(a.inner.root_disk_uuid, b.inner.root_disk_uuid);
    assert_ne!(a.inner.platform_serial_number, b.inner.platform_serial_number);
    assert_ne!(a.inner.mlb, b.inner.mlb);
    assert_ne!(a.inner.rom, b.inner.rom);
    assert_eq!(a.inner.io_mac_address[0] & 0x03, 0x02);
    assert_eq!(a.inner.rom, a.inner.io_mac_address);
    assert_eq!(a.inner.platform_serial_number.len(), 12);
    assert_eq!(a.inner.mlb.len(), 17);
    assert_eq!(a.udid.as_deref(), Some(a.device_id.as_str()));
    let mut same = a.inner.clone();
    same.platform_serial_number_enc.clear();
    same.platform_uuid_enc.clear();
    same.root_disk_uuid_enc.clear();
    same.rom_enc.clear();
    same.mlb_enc.clear();
    open_absinthe::nac::enrich_missing_enc_fields(&mut same).unwrap();
    assert_eq!(serde_json::to_value(&same).unwrap(), serde_json::to_value(&a.inner).unwrap());
}
