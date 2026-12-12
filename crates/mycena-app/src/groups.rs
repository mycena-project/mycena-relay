// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Mycena Project
use mycena_l0_facade::crdt::GroupDocument;
use mycena_l0_facade::data::now_ms;
use rand::RngCore;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub key: [u8; 32],
    pub members: Vec<String>,
    pub created_at_ms: u64,
    #[serde(default)]
    pub crdt: Option<GroupDocument>,
}

impl Group {
    pub fn new(name: String) -> Self {
        let mut key = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut key);
        let id = hex::encode(blake3::hash(&key).as_bytes());
        Self {
            id,
            name,
            key,
            members: Vec::new(),
            created_at_ms: now_ms(),
            crdt: None,
        }
    }

    pub fn export_invite(&self) -> String {
        serde_json::json!({
            "type": "mycena-group-invite",
            "version": 1,
            "id": self.id,
            "name": self.name,
            "key": hex::encode(self.key),
        })
        .to_string()
    }

    pub fn from_invite(json: &str) -> anyhow::Result<Self> {
        // Invites arrive from other people (QR, links, mesh). A general JSON
        // value can nest until the byte cap, so this accepts one flat object
        // and checks every field that is kept.
        const MAX_INVITE_BYTES: usize = 4096;
        const MAX_ID_CHARS: usize = 128;
        const MAX_NAME_CHARS: usize = 256;
        if json.len() > MAX_INVITE_BYTES {
            anyhow::bail!("group invite too large");
        }
        let fields = parse_flat_invite(json)?;
        let kind = require_string(&fields, "type")?;
        if kind != "mycena-group-invite" {
            anyhow::bail!("invalid group invite type");
        }
        match fields.get("version") {
            Some(FlatValue::Number(1)) => {}
            _ => anyhow::bail!("unsupported group invite version"),
        }
        let key_hex = require_string(&fields, "key")?;
        let key_bytes = hex::decode(key_hex)?;
        let key: [u8; 32] = key_bytes
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid key length"))?;
        let id = require_string(&fields, "id")?;
        let name = match fields.get("name") {
            Some(FlatValue::String(value)) => value.as_str(),
            Some(FlatValue::Number(_)) => anyhow::bail!("group name must be a string"),
            None => "Group",
        };
        if id.is_empty() || id.chars().count() > MAX_ID_CHARS {
            anyhow::bail!("invalid group id");
        }
        if name.chars().count() > MAX_NAME_CHARS {
            anyhow::bail!("group name too long");
        }
        Ok(Self {
            id: id.to_string(),
            name: name.to_string(),
            key,
            members: Vec::new(),
            created_at_ms: now_ms(),
            crdt: None,
        })
    }

    pub fn ensure_crdt(&mut self, actor_id: &str) {
        if self.crdt.is_some() {
            return;
        }
        self.crdt = Some(GroupDocument::bootstrap_legacy(
            self.id.clone(),
            self.name.clone(),
            self.key,
            self.members.clone(),
            self.created_at_ms,
            actor_id,
        ));
    }

    pub fn sync_from_crdt(&mut self) {
        let Some(doc) = &self.crdt else {
            return;
        };
        self.name = doc.materialized_name().to_string();
        self.members = doc.materialized_members();
        self.created_at_ms = doc.materialized_created_at_ms();
    }

    pub fn record_peer_seen(&mut self, peer_id: String) {
        if peer_id.is_empty() {
            return;
        }
        if !self.members.iter().any(|p| p == &peer_id) {
            self.members.push(peer_id);
        }
    }

    pub fn record_peer_seen_crdt(&mut self, peer_id: String, actor_id: &str) {
        self.ensure_crdt(actor_id);
        if let Some(doc) = self.crdt.as_mut() {
            doc.add_member(peer_id);
        }
        self.sync_from_crdt();
    }
}

const INVITE_FIELDS: &[&str] = &["id", "key", "name", "type", "version"];
const MAX_INVITE_STRING_BYTES: usize = 1024;

enum FlatValue {
    String(String),
    Number(u64),
}

fn require_string<'a>(
    fields: &'a std::collections::BTreeMap<String, FlatValue>,
    key: &str,
) -> anyhow::Result<&'a str> {
    match fields.get(key) {
        Some(FlatValue::String(value)) => Ok(value.as_str()),
        Some(FlatValue::Number(_)) => anyhow::bail!("group invite field {key} must be a string"),
        None => anyhow::bail!("missing {key}"),
    }
}

/// One JSON object whose values are strings or integers. Nested values are rejected.
fn parse_flat_invite(input: &str) -> anyhow::Result<std::collections::BTreeMap<String, FlatValue>> {
    let mut parser = InviteParser { input, index: 0 };
    parser.skip_ws();
    parser.expect(b'{')?;
    let mut fields = std::collections::BTreeMap::new();
    parser.skip_ws();
    if parser.peek() != Some(b'}') {
        loop {
            parser.skip_ws();
            let key = parser.parse_string()?;
            if !INVITE_FIELDS.contains(&key.as_str()) {
                anyhow::bail!("unexpected group invite field");
            }
            if fields.contains_key(&key) {
                anyhow::bail!("duplicate group invite field");
            }
            parser.skip_ws();
            parser.expect(b':')?;
            parser.skip_ws();
            let value = parser.parse_value()?;
            fields.insert(key, value);
            parser.skip_ws();
            match parser.peek() {
                Some(b',') => {
                    parser.bump();
                    parser.skip_ws();
                    if parser.peek() == Some(b'}') {
                        anyhow::bail!("trailing comma in group invite");
                    }
                }
                Some(b'}') => break,
                _ => anyhow::bail!("invalid group invite"),
            }
        }
    }
    parser.expect(b'}')?;
    parser.skip_ws();
    if parser.index != parser.input.len() {
        anyhow::bail!("trailing data in group invite");
    }
    Ok(fields)
}

struct InviteParser<'a> {
    input: &'a str,
    index: usize,
}

impl<'a> InviteParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.index).copied()
    }

    fn bump(&mut self) {
        self.index += 1;
    }

    fn expect(&mut self, byte: u8) -> anyhow::Result<()> {
        if self.peek() == Some(byte) {
            self.bump();
            Ok(())
        } else {
            anyhow::bail!("invalid group invite")
        }
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.bump();
        }
    }

    fn parse_value(&mut self) -> anyhow::Result<FlatValue> {
        match self.peek() {
            Some(b'"') => Ok(FlatValue::String(self.parse_string()?)),
            Some(b'0'..=b'9') => Ok(FlatValue::Number(self.parse_int()?)),
            _ => anyhow::bail!("group invite field must be a string or integer"),
        }
    }

    fn parse_int(&mut self) -> anyhow::Result<u64> {
        if self.peek() == Some(b'0') {
            self.bump();
            if matches!(self.peek(), Some(b'0'..=b'9')) {
                anyhow::bail!("invalid number");
            }
            return Ok(0);
        }
        let mut number: u64 = 0;
        let mut digits = 0u32;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            digits += 1;
            if digits > 20 {
                anyhow::bail!("number too long");
            }
            let byte = self.peek().unwrap_or(b'0');
            self.bump();
            let digit = u64::from(byte - b'0');
            number = number
                .checked_mul(10)
                .and_then(|value| value.checked_add(digit))
                .ok_or_else(|| anyhow::anyhow!("number overflow"))?;
        }
        if digits == 0 {
            anyhow::bail!("invalid number");
        }
        Ok(number)
    }

    fn parse_string(&mut self) -> anyhow::Result<String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let byte = self
                .peek()
                .ok_or_else(|| anyhow::anyhow!("unterminated string"))?;
            match byte {
                b'"' => {
                    self.bump();
                    return Ok(out);
                }
                b'\\' => {
                    self.bump();
                    out.push(self.parse_escape()?);
                }
                b if b < 0x20 => anyhow::bail!("control character in string"),
                _ => {
                    let rest = self.input.get(self.index..).unwrap_or("");
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("invalid utf-8"))?;
                    out.push(ch);
                    self.index += ch.len_utf8();
                }
            }
            if out.len() > MAX_INVITE_STRING_BYTES {
                anyhow::bail!("string too long");
            }
        }
    }

    fn parse_escape(&mut self) -> anyhow::Result<char> {
        let byte = self.peek().ok_or_else(|| anyhow::anyhow!("bad escape"))?;
        self.bump();
        match byte {
            b'"' | b'\\' | b'/' => Ok(byte as char),
            b'b' => Ok('\u{0008}'),
            b'f' => Ok('\u{000c}'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => self.parse_unicode_escape(),
            _ => anyhow::bail!("bad escape"),
        }
    }

    fn parse_unicode_escape(&mut self) -> anyhow::Result<char> {
        let unit = self.hex4()?;
        if (0xD800..=0xDBFF).contains(&unit) {
            self.expect(b'\\')?;
            self.expect(b'u')?;
            let low = self.hex4()?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                anyhow::bail!("invalid surrogate pair");
            }
            let codepoint = 0x10000 + (((unit - 0xD800) << 10) | (low - 0xDC00));
            char::from_u32(codepoint).ok_or_else(|| anyhow::anyhow!("invalid unicode"))
        } else if (0xDC00..=0xDFFF).contains(&unit) {
            anyhow::bail!("lone surrogate");
        } else {
            char::from_u32(unit).ok_or_else(|| anyhow::anyhow!("invalid unicode"))
        }
    }

    fn hex4(&mut self) -> anyhow::Result<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self
                .peek()
                .ok_or_else(|| anyhow::anyhow!("short unicode escape"))?;
            self.bump();
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => anyhow::bail!("bad unicode escape"),
            };
            value = (value << 4) | u32::from(digit);
        }
        Ok(value)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    #[test]
    fn invite_roundtrip_and_bounds() {
        let g = super::Group::new("Nachbarschaft".into());
        let back = super::Group::from_invite(&g.export_invite()).unwrap();
        assert_eq!(back.id, g.id);
        assert_eq!(back.key, g.key);

        assert!(super::Group::from_invite(&"x".repeat(5000)).is_err());
        assert!(super::Group::from_invite("[]").is_err());
        let no_id = serde_json::json!({"name": "G", "key": hex::encode([7u8; 32])}).to_string();
        assert!(super::Group::from_invite(&no_id).is_err());

        let quoted = super::Group::new("say \"hi\" 🌱".into());
        let restored = super::Group::from_invite(&quoted.export_invite()).unwrap();
        assert_eq!(restored.name, quoted.name);

        let nested = format!(
            r#"{{"type":"mycena-group-invite","version":1,"id":"abc","name":"G","key":"{}","extra":{{"a":1}}}}"#,
            hex::encode([1u8; 32])
        );
        assert!(super::Group::from_invite(&nested).is_err());
    }

    use super::*;

    #[test]
    fn group_invite_roundtrip() {
        let group = Group::new("Test Group".into());
        let invite = group.export_invite();
        let restored = Group::from_invite(&invite).expect("parse");
        assert_eq!(restored.key, group.key);
        assert_eq!(restored.name, "Test Group");
    }

    #[test]
    fn group_record_peer_seen_dedupes() {
        let mut g = Group::new("G".into());
        g.record_peer_seen("peer-a".into());
        g.record_peer_seen("peer-b".into());
        g.record_peer_seen("peer-a".into());
        assert_eq!(g.members, vec!["peer-a".to_string(), "peer-b".to_string()]);
    }

    #[test]
    fn group_or_set_membership_via_crdt() {
        let mut g = Group::new("G".into());
        g.record_peer_seen_crdt("peer-a".into(), "local");
        g.record_peer_seen_crdt("peer-b".into(), "local");
        g.record_peer_seen_crdt("peer-a".into(), "local");
        assert_eq!(g.members.len(), 2);
    }
}
