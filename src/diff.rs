//! Unified transcript diffs with Cram's alignment-sensitive matchers.

use crate::matching;
use std::collections::HashMap;
use std::io::Write;

type Block = (usize, usize, usize);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Equal,
    Replace,
    Delete,
    Insert,
}
#[derive(Clone, Copy)]
struct Op {
    tag: Tag,
    a: usize,
    ae: usize,
    b: usize,
    be: usize,
}

/// Compare LF-separated byte transcripts and return a Cram-style unified diff.
/// An empty result means that all lines matched.
pub fn unified_diff(expected: &[u8], actual: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let a: Vec<&[u8]> = expected.split_inclusive(|b| *b == b'\n').collect();
    let b: Vec<&[u8]> = actual.split_inclusive(|b| *b == b'\n').collect();
    let blocks = matching_blocks(&a, &b);
    let ops = opcodes(&blocks);
    let groups = grouped(ops, 3);
    if groups.is_empty() {
        return Vec::new();
    }
    let mut result = Vec::new();
    result.extend_from_slice(b"--- ");
    result.extend_from_slice(from);
    result.push(b'\n');
    result.extend_from_slice(b"+++ ");
    result.extend_from_slice(to);
    result.push(b'\n');
    for group in groups {
        let first = group.first().unwrap();
        let last = group.last().unwrap();
        writeln!(
            result,
            "@@ -{},{} +{},{} @@",
            first.a + 1,
            last.ae - first.a,
            first.b + 1,
            last.be - first.b
        )
        .unwrap();
        for op in group {
            if op.tag == Tag::Equal {
                for line in &a[op.a..op.ae] {
                    result.push(b' ');
                    result.extend_from_slice(line);
                }
            }
            if matches!(op.tag, Tag::Replace | Tag::Delete) {
                for line in &a[op.a..op.ae] {
                    result.push(b'-');
                    result.extend_from_slice(line);
                }
            }
            if matches!(op.tag, Tag::Replace | Tag::Insert) {
                for line in &b[op.b..op.be] {
                    result.push(b'+');
                    result.extend_from_slice(line);
                }
            }
        }
    }
    result
}

fn matching_blocks(a: &[&[u8]], b: &[&[u8]]) -> Vec<Block> {
    let mut index: HashMap<&[u8], Vec<usize>> = HashMap::new();
    for (i, &line) in b.iter().enumerate() {
        index.entry(line).or_default().push(i);
    }
    // Python's SequenceMatcher ignores popular lines when finding a seed.
    if b.len() >= 200 {
        let limit = b.len() / 100 + 1;
        index.retain(|_, positions| positions.len() <= limit);
    }
    let mut queue = vec![(0, a.len(), 0, b.len())];
    let mut blocks = Vec::new();
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, n) = longest(a, b, &index, (alo, ahi, blo, bhi));
        if n == 0 {
            continue;
        }
        blocks.push((i, j, n));
        if alo < i && blo < j {
            queue.push((alo, i, blo, j));
        }
        if i + n < ahi && j + n < bhi {
            queue.push((i + n, ahi, j + n, bhi));
        }
    }
    blocks.sort_unstable();
    let mut merged: Vec<Block> = Vec::new();
    for (i, j, n) in blocks {
        if let Some(last) = merged.last_mut() {
            if last.0 + last.2 == i && last.1 + last.2 == j {
                last.2 += n;
                continue;
            }
        }
        merged.push((i, j, n));
    }
    merged.push((a.len(), b.len(), 0));
    merged
}

fn longest(
    a: &[&[u8]],
    b: &[&[u8]],
    index: &HashMap<&[u8], Vec<usize>>,
    limits: (usize, usize, usize, usize),
) -> Block {
    let (alo, ahi, blo, bhi) = limits;
    // Cram temporarily substitutes matcher-aligned expected lines before
    // each longest-match search, then restores the original lines for output.
    let mut overlay = a[alo..ahi].to_vec();
    for offset in 0..overlay.len().min(bhi - blo) {
        if matching::matches(overlay[offset], b[blo + offset]) {
            overlay[offset] = b[blo + offset];
        }
    }
    let mut best = (alo, blo, 0);
    let mut previous: HashMap<usize, usize> = HashMap::new();
    for (offset, &line) in overlay.iter().enumerate() {
        let i = alo + offset;
        let mut next = HashMap::new();
        if let Some(positions) = index.get(line) {
            for &j in positions {
                if j < blo {
                    continue;
                }
                if j >= bhi {
                    break;
                }
                let n = j
                    .checked_sub(1)
                    .and_then(|p| previous.get(&p))
                    .copied()
                    .unwrap_or(0)
                    + 1;
                next.insert(j, n);
                if n > best.2 {
                    best = (i + 1 - n, j + 1 - n, n);
                }
            }
        }
        previous = next;
    }
    while best.0 > alo && best.1 > blo && overlay[best.0 - alo - 1] == b[best.1 - 1] {
        best.0 -= 1;
        best.1 -= 1;
        best.2 += 1;
    }
    while best.0 + best.2 < ahi
        && best.1 + best.2 < bhi
        && overlay[best.0 - alo + best.2] == b[best.1 + best.2]
    {
        best.2 += 1;
    }
    best
}

fn opcodes(blocks: &[Block]) -> Vec<Op> {
    let (mut i, mut j) = (0, 0);
    let mut ops = Vec::new();
    for &(a, b, n) in blocks {
        let tag = if i < a && j < b {
            Some(Tag::Replace)
        } else if i < a {
            Some(Tag::Delete)
        } else if j < b {
            Some(Tag::Insert)
        } else {
            None
        };
        if let Some(tag) = tag {
            ops.push(Op {
                tag,
                a: i,
                ae: a,
                b: j,
                be: b,
            });
        }
        if n > 0 {
            ops.push(Op {
                tag: Tag::Equal,
                a,
                ae: a + n,
                b,
                be: b + n,
            });
        }
        i = a + n;
        j = b + n;
    }
    ops
}

fn grouped(mut ops: Vec<Op>, context: usize) -> Vec<Vec<Op>> {
    if ops.is_empty() {
        return Vec::new();
    }
    if ops[0].tag == Tag::Equal {
        ops[0].a = ops[0].a.max(ops[0].ae.saturating_sub(context));
        ops[0].b = ops[0].b.max(ops[0].be.saturating_sub(context));
    }
    let last = ops.len() - 1;
    if ops[last].tag == Tag::Equal {
        ops[last].ae = ops[last].ae.min(ops[last].a + context);
        ops[last].be = ops[last].be.min(ops[last].b + context);
    }
    let mut groups = Vec::new();
    let mut group = Vec::new();
    for mut op in ops {
        if op.tag == Tag::Equal && op.ae - op.a > 2 * context {
            group.push(Op {
                ae: op.a + context,
                be: op.b + context,
                ..op
            });
            groups.push(std::mem::take(&mut group));
            op.a = op.ae - context;
            op.b = op.be - context;
        }
        group.push(op);
    }
    if !group.is_empty() && !(group.len() == 1 && group[0].tag == Tag::Equal) {
        groups.push(group);
    }
    groups
}
