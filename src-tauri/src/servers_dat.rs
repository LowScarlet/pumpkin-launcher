//! Minimal uncompressed NBT reader/writer for Minecraft `servers.dat`.
//! Ensures the default PumpkinCraft server appears in the Multiplayer server list
//! without overwriting servers the player already added manually.

use std::io::{self, Cursor, Read, Write};
use std::path::Path;

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_SHORT: u8 = 2;
const TAG_INT: u8 = 3;
const TAG_LONG: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_DOUBLE: u8 = 6;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

#[derive(Debug, Clone, PartialEq)]
enum NbtValue {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(u8, Vec<NbtValue>),
    Compound(Vec<(String, NbtValue)>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

/// Inserts `server_name` (`server_ip`) at the top of `<game_dir>/servers.dat` if not already listed.
/// Returns `Ok(true)` when the file was created or updated, `Ok(false)` when already present.
pub fn ensure_server_registered(
    game_dir: &Path,
    server_name: &str,
    server_ip: &str,
) -> anyhow::Result<bool> {
    let target_ip = server_ip.trim();
    if target_ip.is_empty() {
        return Ok(false);
    }

    std::fs::create_dir_all(game_dir)?;
    let path = game_dir.join("servers.dat");

    let mut root_fields = if path.exists() {
        let bytes = std::fs::read(&path)?;
        let mut cursor = Cursor::new(&bytes);
        match read_root_compound(&mut cursor) {
            Ok((_, fields)) => fields,
            Err(_) => {
                // If an unexpected/corrupt file exists, keep a backup before recreating.
                let _ = std::fs::copy(&path, game_dir.join("servers.dat.bak"));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    let servers_entry = build_server_compound(server_name, target_ip);
    let mut updated = false;

    if let Some((_, NbtValue::List(elem_tag, items))) =
        root_fields.iter_mut().find(|(k, _)| k == "servers")
    {
        if *elem_tag != TAG_COMPOUND && items.is_empty() {
            *elem_tag = TAG_COMPOUND;
        }
        // When registering the default PumpkinCraft server, prune legacy `play.pumpkincraft.net`
        // or stale same-name entries pointing to a different address (e.g. raw SRV host:port).
        if server_name.eq_ignore_ascii_case("PumpkinCraft") {
            let before_len = items.len();
            items.retain(|item| {
                let NbtValue::Compound(fields) = item else {
                    return true;
                };
                let existing_ip = fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                    ("ip", NbtValue::String(s)) => Some(s.as_str()),
                    _ => None,
                });
                let existing_name = fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                    ("name", NbtValue::String(s)) => Some(s.as_str()),
                    _ => None,
                });
                if let Some(ip) = existing_ip
                    && same_server_ip(ip, "play.pumpkincraft.net")
                    && !same_server_ip(target_ip, "play.pumpkincraft.net")
                {
                    return false;
                }
                if let (Some(name), Some(ip)) = (existing_name, existing_ip)
                    && name.eq_ignore_ascii_case("PumpkinCraft")
                    && !same_server_ip(ip, target_ip)
                {
                    return false;
                }
                true
            });
            if items.len() != before_len {
                updated = true;
            }
        }
        let already_exists = items.iter().any(|item| match item {
            NbtValue::Compound(fields) => fields.iter().any(|(k, v)| {
                k == "ip"
                    && matches!(v, NbtValue::String(existing) if same_server_ip(existing, target_ip))
            }),
            _ => false,
        });
        if !already_exists {
            items.insert(0, servers_entry);
            updated = true;
        }
    } else {
        root_fields.push((
            "servers".to_string(),
            NbtValue::List(TAG_COMPOUND, vec![servers_entry]),
        ));
        updated = true;
    }

    if !updated {
        return Ok(false);
    }

    let mut encoded = Vec::new();
    write_root_compound(&mut encoded, "", &root_fields)?;
    let tmp_path = game_dir.join("servers.dat.tmp");
    std::fs::write(&tmp_path, encoded)?;
    std::fs::rename(tmp_path, path)?;
    Ok(true)
}

fn same_server_ip(a: &str, b: &str) -> bool {
    normalize_default_port(a).eq_ignore_ascii_case(&normalize_default_port(b))
}

fn normalize_default_port(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_suffix(":25565")
        .unwrap_or(trimmed)
        .to_string()
}

fn build_server_compound(name: &str, ip: &str) -> NbtValue {
    NbtValue::Compound(vec![
        ("name".to_string(), NbtValue::String(name.to_string())),
        ("ip".to_string(), NbtValue::String(ip.to_string())),
        ("acceptTextures".to_string(), NbtValue::Byte(1)),
    ])
}

fn read_root_compound(r: &mut impl Read) -> io::Result<(String, Vec<(String, NbtValue)>)> {
    let tag = read_u8(r)?;
    if tag != TAG_COMPOUND {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Root NBT tag is not TAG_Compound",
        ));
    }
    let name = read_string(r)?;
    let NbtValue::Compound(fields) = read_payload(r, TAG_COMPOUND)? else {
        unreachable!()
    };
    Ok((name, fields))
}

fn read_payload(r: &mut impl Read, tag: u8) -> io::Result<NbtValue> {
    match tag {
        TAG_BYTE => Ok(NbtValue::Byte(read_u8(r)? as i8)),
        TAG_SHORT => Ok(NbtValue::Short(read_i16(r)?)),
        TAG_INT => Ok(NbtValue::Int(read_i32(r)?)),
        TAG_LONG => Ok(NbtValue::Long(read_i64(r)?)),
        TAG_FLOAT => Ok(NbtValue::Float(f32::from_bits(read_i32(r)? as u32))),
        TAG_DOUBLE => Ok(NbtValue::Double(f64::from_bits(read_i64(r)? as u64))),
        TAG_BYTE_ARRAY => {
            let len = read_i32(r)?.max(0) as usize;
            let mut buf = vec![0u8; len];
            r.read_exact(&mut buf)?;
            Ok(NbtValue::ByteArray(buf))
        }
        TAG_STRING => Ok(NbtValue::String(read_string(r)?)),
        TAG_LIST => {
            let elem_tag = read_u8(r)?;
            let len = read_i32(r)?.max(0) as usize;
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                items.push(read_payload(r, elem_tag)?);
            }
            Ok(NbtValue::List(elem_tag, items))
        }
        TAG_COMPOUND => {
            let mut fields = Vec::new();
            loop {
                let child_tag = read_u8(r)?;
                if child_tag == TAG_END {
                    break;
                }
                let key = read_string(r)?;
                let val = read_payload(r, child_tag)?;
                fields.push((key, val));
            }
            Ok(NbtValue::Compound(fields))
        }
        TAG_INT_ARRAY => {
            let len = read_i32(r)?.max(0) as usize;
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                items.push(read_i32(r)?);
            }
            Ok(NbtValue::IntArray(items))
        }
        TAG_LONG_ARRAY => {
            let len = read_i32(r)?.max(0) as usize;
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                items.push(read_i64(r)?);
            }
            Ok(NbtValue::LongArray(items))
        }
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Unsupported NBT tag id {other}"),
        )),
    }
}

fn write_root_compound(
    w: &mut impl Write,
    name: &str,
    fields: &[(String, NbtValue)],
) -> io::Result<()> {
    w.write_all(&[TAG_COMPOUND])?;
    write_string(w, name)?;
    write_compound_body(w, fields)
}

fn write_compound_body(w: &mut impl Write, fields: &[(String, NbtValue)]) -> io::Result<()> {
    for (key, val) in fields {
        w.write_all(&[val.tag_id()])?;
        write_string(w, key)?;
        write_payload(w, val)?;
    }
    w.write_all(&[TAG_END])
}

fn write_payload(w: &mut impl Write, val: &NbtValue) -> io::Result<()> {
    match val {
        NbtValue::Byte(v) => w.write_all(&[*v as u8]),
        NbtValue::Short(v) => w.write_all(&v.to_be_bytes()),
        NbtValue::Int(v) => w.write_all(&v.to_be_bytes()),
        NbtValue::Long(v) => w.write_all(&v.to_be_bytes()),
        NbtValue::Float(v) => w.write_all(&v.to_bits().to_be_bytes()),
        NbtValue::Double(v) => w.write_all(&v.to_bits().to_be_bytes()),
        NbtValue::ByteArray(bytes) => {
            w.write_all(&(bytes.len() as i32).to_be_bytes())?;
            w.write_all(bytes)
        }
        NbtValue::String(s) => write_string(w, s),
        NbtValue::List(elem_tag, items) => {
            w.write_all(&[*elem_tag])?;
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for item in items {
                write_payload(w, item)?;
            }
            Ok(())
        }
        NbtValue::Compound(fields) => write_compound_body(w, fields),
        NbtValue::IntArray(items) => {
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for v in items {
                w.write_all(&v.to_be_bytes())?;
            }
            Ok(())
        }
        NbtValue::LongArray(items) => {
            w.write_all(&(items.len() as i32).to_be_bytes())?;
            for v in items {
                w.write_all(&v.to_be_bytes())?;
            }
            Ok(())
        }
    }
}

impl NbtValue {
    fn tag_id(&self) -> u8 {
        match self {
            Self::Byte(_) => TAG_BYTE,
            Self::Short(_) => TAG_SHORT,
            Self::Int(_) => TAG_INT,
            Self::Long(_) => TAG_LONG,
            Self::Float(_) => TAG_FLOAT,
            Self::Double(_) => TAG_DOUBLE,
            Self::ByteArray(_) => TAG_BYTE_ARRAY,
            Self::String(_) => TAG_STRING,
            Self::List(_, _) => TAG_LIST,
            Self::Compound(_) => TAG_COMPOUND,
            Self::IntArray(_) => TAG_INT_ARRAY,
            Self::LongArray(_) => TAG_LONG_ARRAY,
        }
    }
}

fn read_u8(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_i16(r: &mut impl Read) -> io::Result<i16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(i16::from_be_bytes(b))
}

fn read_i32(r: &mut impl Read) -> io::Result<i32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(i32::from_be_bytes(b))
}

fn read_i64(r: &mut impl Read) -> io::Result<i64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(i64::from_be_bytes(b))
}

fn read_string(r: &mut impl Read) -> io::Result<String> {
    let len = read_i16(r)?.max(0) as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn write_string(w: &mut impl Write, s: &str) -> io::Result<()> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidInput, "NBT string exceeds 65535 bytes")
    })?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_preserves_existing_servers() {
        let dir = std::env::temp_dir().join(format!(
            "pumpkincraft_servers_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Seed an existing user server
        assert!(ensure_server_registered(&dir, "Other Server", "play.other.net").unwrap());
        // Prepend legacy PumpkinCraft, then migrate to mc.pumpkinproject.my.id
        assert!(
            ensure_server_registered(&dir, "PumpkinCraft", "play.pumpkincraft.net:25565").unwrap()
        );
        assert!(
            ensure_server_registered(&dir, "PumpkinCraft", "mc.pumpkinproject.my.id").unwrap()
        );
        // Second call with equivalent default port should be a no-op
        assert!(
            !ensure_server_registered(&dir, "PumpkinCraft", "mc.pumpkinproject.my.id:25565")
                .unwrap()
        );

        let bytes = std::fs::read(dir.join("servers.dat")).unwrap();
        let mut cursor = Cursor::new(&bytes);
        let (_, root) = read_root_compound(&mut cursor).unwrap();
        let Some((_, NbtValue::List(_, list))) = root.into_iter().find(|(k, _)| k == "servers")
        else {
            panic!("missing servers list");
        };
        assert_eq!(list.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
