//! Sample lines for each in-game voice, read from the game's English Wwise sound banks.
//!
//! A voice is an actor group, which lists the voice actors it picks from. Each dialogue
//! event in a bank holds a decision tree; its `VO_Actor` level is keyed by the hash of an
//! actor's key and leads to the containers and sounds that actor speaks. A sound streams
//! its audio from `audio/wwise/english/<id>.wem`.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use rpfm_lib::files::pack::Pack;

use super::raw;

const BANKS: &str = "audio/wwise/english/";
const ACTOR_GROUPS: &str = "db/audio_vo_actor_groups_tables/";
const DIALOGUE_EVENT: u8 = 15;
const SOUND: u8 = 2;
/// Object types that sit in the actor-mixer hierarchy, with a parent.
const NODES: [u8; 5] = [SOUND, 5, 6, ACTOR_MIXER, 9];
/// A folder of unrelated sounds, which a line's containers sit in but never lead into.
const ACTOR_MIXER: u8 = 7;
const VORBIS: u32 = 0x0004_0001;

/// The streamed lines of every voice actor, by the hash of the actor's key.
pub(crate) struct VoiceLines {
    groups: BTreeMap<String, BTreeSet<String>>,
    lines: BTreeMap<u32, BTreeSet<u32>>,
}

impl VoiceLines {
    pub(crate) fn read(pack: &Pack) -> Result<Self> {
        let mut groups = BTreeMap::<String, BTreeSet<String>>::new();
        for path in pack
            .files()
            .keys()
            .filter(|path| path.starts_with(ACTOR_GROUPS))
        {
            for (group, actor) in group_members(&raw(pack, path)?) {
                groups.entry(group).or_default().insert(actor);
            }
        }
        let mut lines = BTreeMap::<u32, BTreeSet<u32>>::new();
        let mut banks: Vec<_> = pack
            .files()
            .keys()
            .filter(|path| path.starts_with(BANKS) && path.ends_with(".bnk"))
            .cloned()
            .collect();
        banks.sort();
        for bank in banks {
            // A bank this reader does not understand only loses its lines.
            let Ok(bytes) = raw(pack, &bank) else {
                continue;
            };
            for (actor, sources) in bank_lines(&bytes).unwrap_or_default() {
                lines.entry(actor).or_default().extend(
                    sources
                        .into_iter()
                        .filter(|id| pack.files().contains_key(&wem_path(*id))),
                );
            }
        }
        Ok(Self { groups, lines })
    }

    /// The lines a voice speaks: its actors' lines, or, for a voice that is itself an
    /// actor, its own.
    pub(crate) fn lines(&self, voice: &str) -> Vec<u32> {
        let actors = self.groups.get(voice).map_or_else(
            || vec![voice],
            |actors| actors.iter().map(String::as_str).collect(),
        );
        let mut lines: Vec<u32> = actors
            .into_iter()
            .filter_map(|actor| self.lines.get(&fnv(actor)))
            .flatten()
            .copied()
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }
}

pub(crate) fn wem_path(id: u32) -> String {
    format!("{BANKS}{id}.wem")
}

/// Wwise's 32-bit FNV-1 hash of a lowercased name.
fn fnv(name: &str) -> u32 {
    name.bytes().fold(2_166_136_261, |hash, byte| {
        hash.wrapping_mul(16_777_619) ^ u32::from(byte.to_ascii_lowercase())
    })
}

/// Each row of `audio_vo_actor_groups` names its group, then one actor of it.
fn group_members(table: &[u8]) -> Vec<(String, String)> {
    let mut members = Vec::new();
    let mut group = None;
    for text in strings(table) {
        if text.starts_with("vo_actor_group_") {
            group = Some(text);
        } else if text.starts_with("vo_actor_")
            && let Some(group) = group.take()
        {
            members.push((group, text));
        }
    }
    members
}

/// The length-prefixed ASCII strings in a table, in order.
fn strings(bytes: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    let mut at = 0;
    while at + 2 < bytes.len() {
        let len = usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
        let text = bytes.get(at + 2..at + 2 + len);
        match text {
            Some(text) if len >= 3 && text.iter().all(u8::is_ascii_graphic) => {
                found.push(String::from_utf8_lossy(text).into_owned());
                at += 2 + len;
            }
            _ => at += 1,
        }
    }
    found
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn u8(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(self.0.get(at..at + 2)?.try_into().ok()?))
    }

    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.0.get(at..at + 4)?.try_into().ok()?))
    }
}

/// Every streamed Vorbis source each actor speaks in one bank, by actor hash.
fn bank_lines(bank: &[u8]) -> Option<BTreeMap<u32, BTreeSet<u32>>> {
    let data = Reader(bank);
    let mut at = 0;
    let mut hierarchy = None;
    while at + 8 <= bank.len() {
        let size = data.u32(at + 4)? as usize;
        if bank.get(at..at + 4)? == b"HIRC" {
            hierarchy = bank.get(at + 8..at + 8 + size);
        }
        at += 8 + size;
    }
    let hierarchy = Reader(hierarchy?);
    let actor = fnv("VO_Actor");
    let mut children = BTreeMap::<u32, Vec<u32>>::new();
    let mut sources = BTreeMap::<u32, u32>::new();
    let mut mixers = BTreeSet::<u32>::new();
    let mut leaves = Vec::<(u32, u32)>::new();
    let mut at = 4;
    for _ in 0..hierarchy.u32(0)? {
        let kind = hierarchy.u8(at)?;
        let size = hierarchy.u32(at + 1)? as usize;
        let body = Reader(hierarchy.0.get(at + 5..at + 5 + size)?);
        at += 5 + size;
        if NODES.contains(&kind) {
            let id = body.u32(0)?;
            if kind == ACTOR_MIXER {
                mixers.insert(id);
            }
            let mut at = 4;
            if kind == SOUND {
                let plugin = body.u32(at)?;
                let streamed = body.u8(at + 4)? != 0;
                if plugin == VORBIS && streamed {
                    sources.insert(id, body.u32(at + 5)?);
                }
                at += 14;
                if plugin & 0xF == 2 {
                    at += 4 + body.u32(at)? as usize;
                }
            }
            // Effects, then the attachment flag and the bus, then the parent.
            let effects = usize::from(body.u8(at + 1)?);
            at += 2 + if effects > 0 { 1 + effects * 7 } else { 0 };
            let parent = body.u32(at + 5)?;
            children.entry(parent).or_default().push(id);
        } else if kind == DIALOGUE_EVENT {
            let depth = body.u32(5)? as usize;
            let arguments: Vec<u32> = (0..depth)
                .map(|level| body.u32(9 + 4 * level))
                .collect::<Option<_>>()?;
            let Some(level) = arguments.iter().position(|group| *group == actor) else {
                continue;
            };
            let start = 9 + 5 * depth;
            let size = body.u32(start)? as usize;
            let tree = Reader(body.0.get(start + 5..start + 5 + size)?);
            tree_leaves(&tree, 0, 0, depth, level, None, &mut leaves);
        }
    }
    let mut lines = BTreeMap::<u32, BTreeSet<u32>>::new();
    for (actor, node) in leaves {
        let mut stack = vec![node];
        let mut seen = BTreeSet::new();
        while let Some(node) = stack.pop() {
            if !seen.insert(node) || mixers.contains(&node) {
                continue;
            }
            if let Some(source) = sources.get(&node) {
                lines.entry(actor).or_default().insert(*source);
            }
            stack.extend(children.get(&node).into_iter().flatten());
        }
    }
    Some(lines)
}

/// Walks a decision tree of 12-byte nodes, collecting each leaf's audio node with the
/// key chosen at the actor level.
fn tree_leaves(
    tree: &Reader<'_>,
    node: usize,
    depth: usize,
    max: usize,
    actor_level: usize,
    actor: Option<u32>,
    leaves: &mut Vec<(u32, u32)>,
) {
    let at = node * 12;
    let Some(key) = tree.u32(at) else {
        return;
    };
    // The root carries no key; a node at depth d holds the key for argument d - 1.
    let actor = if depth == actor_level + 1 {
        Some(key)
    } else {
        actor
    };
    if depth == max {
        if let (Some(actor), Some(audio)) = (actor, tree.u32(at + 4)) {
            leaves.push((actor, audio));
        }
        return;
    }
    let (Some(first), Some(count)) = (tree.u16(at + 4), tree.u16(at + 6)) else {
        return;
    };
    let first = usize::from(first);
    for child in first..first + usize::from(count) {
        // Children always follow their parent, which also stops a malformed tree looping.
        if child > node {
            tree_leaves(tree, child, depth + 1, max, actor_level, actor, leaves);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(kind: u8, body: Vec<u8>) -> Vec<u8> {
        let mut bytes = vec![kind];
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// No effects, no attachment override, no bus, then the parent.
    fn node(id: u32, parent: u32) -> Vec<u8> {
        let mut body = id.to_le_bytes().to_vec();
        body.extend([0, 0, 0]);
        body.extend(0u32.to_le_bytes());
        body.extend(parent.to_le_bytes());
        body
    }

    fn sound(id: u32, source: u32, parent: u32) -> Vec<u8> {
        let mut body = id.to_le_bytes().to_vec();
        body.extend(VORBIS.to_le_bytes());
        body.push(2);
        body.extend(source.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.push(0);
        body.extend(&node(id, parent)[4..]);
        object(SOUND, body)
    }

    fn dialogue_event(id: u32, actor: &str, audio: u32) -> Vec<u8> {
        let mut tree = Vec::new();
        for (key, first, count) in [(0u32, 1u16, 1u16)] {
            tree.extend(key.to_le_bytes());
            tree.extend(first.to_le_bytes());
            tree.extend(count.to_le_bytes());
            tree.extend([0, 0, 0, 0]);
        }
        tree.extend(fnv(actor).to_le_bytes());
        tree.extend(audio.to_le_bytes());
        tree.extend([0, 0, 0, 0]);
        let mut body = id.to_le_bytes().to_vec();
        body.push(100);
        body.extend(1u32.to_le_bytes());
        body.extend(fnv("VO_Actor").to_le_bytes());
        body.push(0);
        body.extend((tree.len() as u32).to_le_bytes());
        body.push(0);
        body.extend(tree);
        object(DIALOGUE_EVENT, body)
    }

    #[test]
    fn an_actors_lines_are_the_sounds_under_its_leaf_only() {
        let objects = [
            object(ACTOR_MIXER, node(10, 0)),
            object(5, node(20, 10)),
            sound(30, 3000, 20),
            sound(31, 3100, 10),
            dialogue_event(40, "vo_actor_hero_Test", 20),
            // A leaf on the mixer itself would reach every sound in it.
            dialogue_event(41, "vo_actor_hero_Other", 10),
        ];
        let mut hierarchy = (objects.len() as u32).to_le_bytes().to_vec();
        hierarchy.extend(objects.concat());
        let mut bank = b"HIRC".to_vec();
        bank.extend((hierarchy.len() as u32).to_le_bytes());
        bank.extend(hierarchy);
        let lines = bank_lines(&bank).unwrap();
        assert_eq!(lines[&fnv("vo_actor_hero_Test")], BTreeSet::from([3000]));
        assert!(!lines.contains_key(&fnv("vo_actor_hero_Other")));
    }

    #[test]
    fn names_hash_as_wwise_does() {
        assert_eq!(fnv("VO_Actor"), 0x06b1_f172);
        assert_eq!(fnv("vo_actor_hero_Guan_Yu"), 0x367d_69fe);
    }
}
