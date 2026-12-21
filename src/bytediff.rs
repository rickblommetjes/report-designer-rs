//! Where two versions of a package differ, byte for byte.
//!
//! Entries are compared by their uncompressed content. The ZIP container itself is expected to
//! differ after any save. For an entry that changed, the differences are given as hunks of
//! markup tokens: a tag, or the text between two tags.

use serde::Serialize;

use crate::Error;
use crate::package::Package;

/// Above this many token pairs, a changed stretch is reported as one hunk.
const MAX_ALIGNMENT: usize = 4_000_000;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ByteDiff {
    /// Entries with identical content.
    pub identical: usize,
    pub changed: Vec<EntryDiff>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EntryDiff {
    pub name: String,
    pub bytes_before: usize,
    pub bytes_after: usize,
    pub hunks: Vec<Hunk>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Hunk {
    /// Offset in the entry as it was before.
    pub offset: usize,
    pub removed: String,
    pub added: String,
}

impl ByteDiff {
    pub fn of(before: &[u8], after: &[u8]) -> Result<ByteDiff, Error> {
        let (before, after) = (Package::read(before)?, Package::read(after)?);
        let mut diff = ByteDiff::default();
        for b in &before.entries {
            match after.get(&b.name) {
                Some(a) if a == b.bytes.as_slice() => diff.identical += 1,
                Some(a) => diff.changed.push(EntryDiff {
                    name: b.name.clone(),
                    bytes_before: b.bytes.len(),
                    bytes_after: a.len(),
                    hunks: hunks(&b.bytes, a),
                }),
                None => diff.removed.push(b.name.clone()),
            }
        }
        diff.added = after
            .entries
            .iter()
            .filter(|a| before.get(&a.name).is_none())
            .map(|a| a.name.clone())
            .collect();
        Ok(diff)
    }

    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty() && self.added.is_empty()
    }

    /// A plain-text report for a terminal.
    pub fn report(&self) -> String {
        let mut out = format!(
            "{} entries identical, {} changed, {} removed, {} added\n",
            self.identical,
            self.changed.len(),
            self.removed.len(),
            self.added.len()
        );
        for name in &self.removed {
            out.push_str(&format!("removed {name}\n"));
        }
        for name in &self.added {
            out.push_str(&format!("added   {name}\n"));
        }
        for entry in &self.changed {
            out.push_str(&format!(
                "changed {} ({} -> {} bytes, {} hunks)\n",
                entry.name,
                entry.bytes_before,
                entry.bytes_after,
                entry.hunks.len()
            ));
            for hunk in &entry.hunks {
                out.push_str(&format!("  @{}\n", hunk.offset));
                if !hunk.removed.is_empty() {
                    out.push_str(&format!("    - {}\n", hunk.removed));
                }
                if !hunk.added.is_empty() {
                    out.push_str(&format!("    + {}\n", hunk.added));
                }
            }
        }
        out
    }
}

/// Splits markup into tags and the text between them. Other bytes come out as one token.
fn tokens(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, byte) in bytes.iter().enumerate() {
        if *byte == b'<' && at > start {
            out.push(&bytes[start..at]);
            start = at;
        } else if *byte == b'>' {
            out.push(&bytes[start..=at]);
            start = at + 1;
        }
    }
    if start < bytes.len() {
        out.push(&bytes[start..]);
    }
    out
}

fn hunks(before: &[u8], after: &[u8]) -> Vec<Hunk> {
    let (b, a) = (tokens(before), tokens(after));
    let prefix = b.iter().zip(&a).take_while(|(x, y)| x == y).count();
    let suffix = b[prefix..]
        .iter()
        .rev()
        .zip(a[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (b_mid, a_mid) = (&b[prefix..b.len() - suffix], &a[prefix..a.len() - suffix]);
    let offset_of = |index: usize| b[..index].iter().map(|t| t.len()).sum::<usize>();
    let text = |tokens: &[&[u8]]| String::from_utf8_lossy(&tokens.concat()).into_owned();

    if b_mid.len().saturating_mul(a_mid.len()) > MAX_ALIGNMENT {
        return vec![Hunk {
            offset: offset_of(prefix),
            removed: text(b_mid),
            added: text(a_mid),
        }];
    }
    // Longest common subsequence of the differing stretch, then walk it.
    let (n, m) = (b_mid.len(), a_mid.len());
    let mut table = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * (m + 1) + j] = if b_mid[i] == a_mid[j] {
                table[(i + 1) * (m + 1) + j + 1] + 1
            } else {
                table[(i + 1) * (m + 1) + j].max(table[i * (m + 1) + j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && b_mid[i] == a_mid[j] {
            i += 1;
            j += 1;
            continue;
        }
        let (start_i, start_j) = (i, j);
        while (i < n || j < m) && !(i < n && j < m && b_mid[i] == a_mid[j]) {
            if j < m && (i == n || table[i * (m + 1) + j + 1] >= table[(i + 1) * (m + 1) + j]) {
                j += 1;
            } else {
                i += 1;
            }
        }
        out.push(Hunk {
            offset: offset_of(prefix + start_i),
            removed: text(&b_mid[start_i..i]),
            added: text(&a_mid[start_j..j]),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunks_name_the_tokens_that_differ_and_where() {
        let before = b"<a><b x='1'/>text<c/><d/></a>";
        let after = b"<a><b x='2'/>text<c/><n/><d/></a> ";
        assert_eq!(
            hunks(before, after),
            [
                Hunk {
                    offset: 3,
                    removed: "<b x='1'/>".into(),
                    added: "<b x='2'/>".into()
                },
                Hunk {
                    offset: 21,
                    removed: "".into(),
                    added: "<n/>".into()
                },
                Hunk {
                    offset: 29,
                    removed: "".into(),
                    added: " ".into()
                },
            ]
        );
        assert!(hunks(before, before).is_empty());
    }
}
