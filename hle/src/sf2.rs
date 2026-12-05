// SPDX-License-Identifier: MIT
//! A SoundFont 2 cut down to the presets the game's music plays ([`subset`]): the built-in
//! SoundFont of the music is made so (docs/DEVELOPMENT.md, "The music's SoundFont"), the few
//! instruments of a General MIDI bank that the MIDI files use ([`wanted_by_midi`]) instead of all
//! of them. Taken over from WarioLand3Recomp.
//!
//! The file (RIFF `sfbk`): `INFO` as it is; `sdta` with the samples kept (each followed by the
//! 46 zero points the format asks for); `pdta`, the presets, instruments and samples kept with
//! their zones, generators and modulators, their indices made again. A percussion preset keeps
//! only the zones whose key range holds a key asked for.

use std::collections::BTreeSet;

/// The generators that name an instrument (in a preset's zone), a sample (in an instrument's)
/// and a zone's keys.
const GEN_INSTRUMENT: u16 = 41;
const GEN_KEY_RANGE: u16 = 43;
const GEN_SAMPLE: u16 = 53;
/// Zero points after each sample.
const GUARD: u32 = 46;

/// A preset to keep: its bank and program, and for a percussion kit the keys (none: all).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Want {
    pub bank: u16,
    pub program: u16,
    pub keys: Option<Vec<u8>>,
}

/// A chunk of the file: its id and its bytes.
struct Chunk<'a> {
    id: [u8; 4],
    data: &'a [u8],
}

fn chunks(mut b: &[u8]) -> Result<Vec<Chunk<'_>>, String> {
    let mut out = Vec::new();
    while b.len() >= 8 {
        let id: [u8; 4] = b[..4].try_into().unwrap();
        let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        let data = b.get(8..8 + n).ok_or("a chunk runs past the file")?;
        out.push(Chunk { id, data });
        b = &b[(8 + n + (n & 1)).min(b.len())..];
    }
    Ok(out)
}

/// A `LIST` chunk's kind and its chunks.
fn list<'a>(c: &Chunk<'a>) -> Result<([u8; 4], Vec<Chunk<'a>>), String> {
    if &c.id != b"LIST" || c.data.len() < 4 {
        return Err("a LIST chunk was expected".into());
    }
    Ok((c.data[..4].try_into().unwrap(), chunks(&c.data[4..])?))
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// The records of a `pdta` chunk, `size` bytes each (the terminal one included).
fn records(data: &[u8], size: usize) -> Vec<&[u8]> {
    data.chunks_exact(size).collect()
}

/// A zone: its generators and modulators (raw records).
struct Zone<'a> {
    gens: Vec<&'a [u8]>,
    mods: Vec<&'a [u8]>,
}

impl Zone<'_> {
    fn gen(&self, oper: u16) -> Option<u16> {
        self.gens
            .iter()
            .find(|g| u16_at(g, 0) == oper)
            .map(|g| u16_at(g, 2))
    }

    /// Whether the zone's keys hold one of `keys` (a zone without a range holds all).
    fn has_key(&self, keys: &[u8]) -> bool {
        match self.gen(GEN_KEY_RANGE) {
            Some(r) => {
                let (lo, hi) = ((r & 0xff) as u8, (r >> 8) as u8);
                keys.iter().any(|k| (lo..=hi).contains(k))
            }
            None => true,
        }
    }
}

/// The zones of header `i` (headers' bag index at `bag_at`, `size` bytes each).
fn zones<'a>(
    headers: &[&[u8]],
    bag_at: usize,
    i: usize,
    bags: &[&[u8]],
    gens: &[&'a [u8]],
    mods: &[&'a [u8]],
) -> Vec<Zone<'a>> {
    let (b0, b1) = (
        u16_at(headers[i], bag_at) as usize,
        u16_at(headers[i + 1], bag_at) as usize,
    );
    (b0..b1.min(bags.len().saturating_sub(1)))
        .map(|b| {
            let (g0, g1) = (u16_at(bags[b], 0) as usize, u16_at(bags[b + 1], 0) as usize);
            let (m0, m1) = (u16_at(bags[b], 2) as usize, u16_at(bags[b + 1], 2) as usize);
            Zone {
                gens: gens[g0.min(gens.len())..g1.min(gens.len())].to_vec(),
                mods: mods[m0.min(mods.len())..m1.min(mods.len())].to_vec(),
            }
        })
        .collect()
}

/// Writes headers with their zones: the headers (`name_len` bytes of each kept, then the bag
/// index), the bags, generators (an index generator rewritten by `remap`) and modulators, each
/// with its terminal record.
struct Out {
    headers: Vec<u8>,
    bags: Vec<u8>,
    gens: Vec<u8>,
    mods: Vec<u8>,
}

impl Out {
    fn new() -> Out {
        Out {
            headers: Vec::new(),
            bags: Vec::new(),
            gens: Vec::new(),
            mods: Vec::new(),
        }
    }

    fn bag(&mut self) {
        let (g, m) = ((self.gens.len() / 4) as u16, (self.mods.len() / 10) as u16);
        self.bags.extend_from_slice(&g.to_le_bytes());
        self.bags.extend_from_slice(&m.to_le_bytes());
    }

    fn zone(&mut self, z: &Zone, index_gen: u16, remap: &dyn Fn(u16) -> u16) {
        self.bag();
        for g in &z.gens {
            let oper = u16_at(g, 0);
            self.gens.extend_from_slice(&g[..2]);
            let amount = if oper == index_gen {
                remap(u16_at(g, 2))
            } else {
                u16_at(g, 2)
            };
            self.gens.extend_from_slice(&amount.to_le_bytes());
        }
        for m in &z.mods {
            self.mods.extend_from_slice(m);
        }
    }

    fn bag_index(&self) -> u16 {
        (self.bags.len() / 4) as u16
    }

    /// The terminal bag, generator and modulator.
    fn finish(&mut self) {
        self.bag();
        self.gens.extend_from_slice(&[0; 4]);
        self.mods.extend_from_slice(&[0; 10]);
    }
}

fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(data.len() + 9);
    v.extend_from_slice(id);
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(data);
    if data.len() & 1 == 1 {
        v.push(0);
    }
    v
}

fn list_chunk(kind: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    let mut data = kind.to_vec();
    for p in parts {
        data.extend_from_slice(p);
    }
    chunk(b"LIST", &data)
}

/// `sf2` with only the presets `want` names (a percussion kit with only the zones for its
/// keys), their instruments and samples.
pub fn subset(sf2: &[u8], want: &[Want]) -> Result<Vec<u8>, String> {
    if sf2.len() < 12 || &sf2[..4] != b"RIFF" || &sf2[8..12] != b"sfbk" {
        return Err("not a SoundFont 2 file".into());
    }
    let top = chunks(&sf2[12..])?;
    let (mut info, mut sdta, mut pdta) = (None, None, None);
    for c in &top {
        match list(c)? {
            (k, l) if &k == b"INFO" => info = Some((c.data, l)),
            (k, l) if &k == b"sdta" => sdta = Some(l),
            (k, l) if &k == b"pdta" => pdta = Some(l),
            _ => {}
        }
    }
    let (info, sdta, pdta) = (
        info.ok_or("no INFO")?.0,
        sdta.ok_or("no sdta")?,
        pdta.ok_or("no pdta")?,
    );
    fn part<'a>(l: &[Chunk<'a>], id: &[u8; 4]) -> Option<&'a [u8]> {
        l.iter().find(|c| &c.id == id).map(|c| c.data)
    }
    let smpl = part(&sdta, b"smpl").ok_or("no smpl")?;
    let sm24 = part(&sdta, b"sm24");
    let p = |id: &[u8; 4], size| {
        part(&pdta, id)
            .map(|d| records(d, size))
            .ok_or(format!("no {}", String::from_utf8_lossy(id)))
    };
    let (phdr, pbag, pmod, pgen) = (
        p(b"phdr", 38)?,
        p(b"pbag", 4)?,
        p(b"pmod", 10)?,
        p(b"pgen", 4)?,
    );
    let (inst, ibag, imod, igen) = (
        p(b"inst", 22)?,
        p(b"ibag", 4)?,
        p(b"imod", 10)?,
        p(b"igen", 4)?,
    );
    let shdr = p(b"shdr", 46)?;
    if phdr.len() < 2 || inst.len() < 2 || shdr.is_empty() {
        return Err("no presets".into());
    }

    // The presets kept, each with its zones (a kit's only for its keys), in the file's order.
    let mut presets = Vec::new();
    for i in 0..phdr.len() - 1 {
        let (program, bank) = (u16_at(phdr[i], 20), u16_at(phdr[i], 22));
        let Some(w) = want.iter().find(|w| (w.bank, w.program) == (bank, program)) else {
            continue;
        };
        let zs: Vec<Zone> = zones(&phdr, 24, i, &pbag, &pgen, &pmod)
            .into_iter()
            .filter(|z| {
                z.gen(GEN_INSTRUMENT).is_none() || w.keys.as_ref().is_none_or(|k| z.has_key(k))
            })
            .collect();
        presets.push((i, zs, w.keys.clone()));
    }
    if presets.len() < want.len() {
        let found: Vec<(u16, u16)> = presets
            .iter()
            .map(|(i, ..)| (u16_at(phdr[*i], 22), u16_at(phdr[*i], 20)))
            .collect();
        let missing: Vec<_> = want
            .iter()
            .filter(|w| !found.contains(&(w.bank, w.program)))
            .map(|w| (w.bank, w.program))
            .collect();
        return Err(format!(
            "presets not in the SoundFont (bank, program): {missing:?}"
        ));
    }

    // The instruments they play, with the keys asked of each (none: all).
    let mut instruments: std::collections::BTreeMap<u16, Option<BTreeSet<u8>>> = Default::default();
    for (_, zs, keys) in &presets {
        for z in zs {
            if let Some(n) = z.gen(GEN_INSTRUMENT) {
                if n as usize >= inst.len() - 1 {
                    return Err(format!(
                        "preset zone names instrument {n}, which is not there"
                    ));
                }
                let e = instruments
                    .entry(n)
                    .or_insert_with(|| keys.as_ref().map(|_| BTreeSet::new()));
                match (e, keys) {
                    (Some(set), Some(k)) => set.extend(k.iter().copied()),
                    (e, _) => *e = None,
                }
            }
        }
    }
    let inst_zones: Vec<(u16, Vec<Zone>)> = instruments
        .iter()
        .map(|(&n, keys)| {
            let zs = zones(&inst, 20, n as usize, &ibag, &igen, &imod)
                .into_iter()
                .filter(|z| {
                    let keys: Option<Vec<u8>> = keys.as_ref().map(|s| s.iter().copied().collect());
                    z.gen(GEN_SAMPLE).is_none() || keys.as_ref().is_none_or(|k| z.has_key(k))
                })
                .collect();
            (n, zs)
        })
        .collect();

    // The samples they play, and those linked to them (stereo pairs).
    let mut samples = BTreeSet::new();
    for (_, zs) in &inst_zones {
        for z in zs {
            if let Some(s) = z.gen(GEN_SAMPLE) {
                samples.insert(s);
            }
        }
    }
    loop {
        let linked: Vec<u16> = samples
            .iter()
            .filter(|&&s| (s as usize) < shdr.len() - 1)
            .map(|&s| (u16_at(shdr[s as usize], 44), u16_at(shdr[s as usize], 42)))
            .filter(|&(kind, _)| kind & 0x0e != 0)
            .map(|(_, link)| link)
            .filter(|l| !samples.contains(l) && (*l as usize) < shdr.len() - 1)
            .collect();
        if linked.is_empty() {
            break;
        }
        samples.extend(linked);
    }
    let samples: Vec<u16> = samples.into_iter().collect();
    let sample_index = |s: u16| samples.iter().position(|&x| x == s).unwrap_or(0) as u16;
    let inst_index = |n: u16| inst_zones.iter().position(|(m, _)| *m == n).unwrap_or(0) as u16;

    // The sample data: each kept sample's points, then the guard.
    let (mut new_smpl, mut new_sm24, mut new_shdr) = (Vec::new(), Vec::new(), Vec::new());
    for &s in &samples {
        let h = shdr[s as usize];
        let (start, end) = (u32_at(h, 20), u32_at(h, 24));
        let (loop_start, loop_end) = (u32_at(h, 28), u32_at(h, 32));
        if start > end || end as usize * 2 > smpl.len() {
            return Err(format!("sample {s} lies outside the sample data"));
        }
        let at = (new_smpl.len() / 2) as u32;
        new_smpl.extend_from_slice(&smpl[start as usize * 2..end as usize * 2]);
        new_smpl.extend(std::iter::repeat_n(0u8, GUARD as usize * 2));
        if let Some(lo) = sm24 {
            let part = lo.get(start as usize..end as usize).unwrap_or(&[]);
            new_sm24.extend_from_slice(part);
            new_sm24.extend(std::iter::repeat_n(
                0u8,
                (end - start) as usize - part.len(),
            ));
            new_sm24.extend(std::iter::repeat_n(0u8, GUARD as usize));
        }
        let shift = |x: u32| x.saturating_sub(start) + at;
        new_shdr.extend_from_slice(&h[..20]);
        for v in [shift(start), shift(end), shift(loop_start), shift(loop_end)] {
            new_shdr.extend_from_slice(&v.to_le_bytes());
        }
        new_shdr.extend_from_slice(&h[36..42]);
        let link = u16_at(h, 42);
        let link = if samples.contains(&link) {
            sample_index(link)
        } else {
            0
        };
        new_shdr.extend_from_slice(&link.to_le_bytes());
        new_shdr.extend_from_slice(&h[44..46]);
    }
    let mut eos = [0u8; 46];
    eos[..3].copy_from_slice(b"EOS");
    new_shdr.extend_from_slice(&eos);

    // The instruments, then the presets.
    let mut i_out = Out::new();
    for (n, zs) in &inst_zones {
        i_out.headers.extend_from_slice(&inst[*n as usize][..20]);
        i_out
            .headers
            .extend_from_slice(&i_out.bag_index().to_le_bytes());
        for z in zs {
            i_out.zone(z, GEN_SAMPLE, &sample_index);
        }
    }
    let mut eoi = [0u8; 22];
    eoi[..3].copy_from_slice(b"EOI");
    eoi[20..22].copy_from_slice(&i_out.bag_index().to_le_bytes());
    i_out.headers.extend_from_slice(&eoi);
    i_out.finish();

    let mut p_out = Out::new();
    for (i, zs, _) in &presets {
        let h = phdr[*i];
        p_out.headers.extend_from_slice(&h[..24]);
        p_out
            .headers
            .extend_from_slice(&p_out.bag_index().to_le_bytes());
        p_out.headers.extend_from_slice(&h[26..38]);
        for z in zs {
            p_out.zone(z, GEN_INSTRUMENT, &inst_index);
        }
    }
    let mut eop = [0u8; 38];
    eop[..3].copy_from_slice(b"EOP");
    eop[24..26].copy_from_slice(&p_out.bag_index().to_le_bytes());
    p_out.headers.extend_from_slice(&eop);
    p_out.finish();

    let mut sdta_parts = vec![chunk(b"smpl", &new_smpl)];
    if sm24.is_some() {
        sdta_parts.push(chunk(b"sm24", &new_sm24));
    }
    let body = [
        chunk(b"LIST", info),
        list_chunk(b"sdta", &sdta_parts),
        list_chunk(
            b"pdta",
            &[
                chunk(b"phdr", &p_out.headers),
                chunk(b"pbag", &p_out.bags),
                chunk(b"pmod", &p_out.mods),
                chunk(b"pgen", &p_out.gens),
                chunk(b"inst", &i_out.headers),
                chunk(b"ibag", &i_out.bags),
                chunk(b"imod", &i_out.mods),
                chunk(b"igen", &i_out.gens),
                chunk(b"shdr", &new_shdr),
            ],
        ),
    ]
    .concat();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"sfbk");
    out.extend_from_slice(&body);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A SoundFont of two presets (a melodic one and a kit of two keys), each its own
    /// instrument, each zone its own sample.
    fn font() -> Vec<u8> {
        let name = |s: &str, n: usize| {
            let mut v = s.as_bytes().to_vec();
            v.resize(n, 0);
            v
        };
        let mut smpl = Vec::new();
        let mut shdr = Vec::new();
        for (i, len) in [10u32, 20, 30].iter().enumerate() {
            let start = (smpl.len() / 2) as u32;
            for k in 0..*len {
                smpl.extend_from_slice(&((i as i16 + 1) * 100 + k as i16).to_le_bytes());
            }
            smpl.extend(std::iter::repeat_n(0u8, 92));
            shdr.extend(name(&format!("s{i}"), 20));
            for v in [start, start + len, start + 1, start + len - 1, 22050] {
                shdr.extend_from_slice(&v.to_le_bytes());
            }
            shdr.extend_from_slice(&[60, 0, 0, 0, 1, 0]);
        }
        shdr.extend(name("EOS", 46));
        // Instruments: 0 melodic (sample 0), 1 kit (sample 1 at key 36, sample 2 at 38).
        let mut igen = Vec::new();
        let mut ibag = Vec::new();
        let zone = |gens: &mut Vec<u8>, bags: &mut Vec<u8>, list: &[(u16, u16)]| {
            bags.extend_from_slice(&((gens.len() / 4) as u16).to_le_bytes());
            bags.extend_from_slice(&0u16.to_le_bytes());
            for (o, a) in list {
                gens.extend_from_slice(&o.to_le_bytes());
                gens.extend_from_slice(&a.to_le_bytes());
            }
        };
        zone(&mut igen, &mut ibag, &[(GEN_SAMPLE, 0)]);
        zone(
            &mut igen,
            &mut ibag,
            &[(GEN_KEY_RANGE, 36 | 36 << 8), (GEN_SAMPLE, 1)],
        );
        zone(
            &mut igen,
            &mut ibag,
            &[(GEN_KEY_RANGE, 38 | 38 << 8), (GEN_SAMPLE, 2)],
        );
        zone(&mut igen, &mut ibag, &[]);
        igen.extend_from_slice(&[0; 4]);
        let mut inst = Vec::new();
        for (n, bag) in [("melody", 0u16), ("kit", 1), ("EOI", 3)] {
            inst.extend(name(n, 20));
            inst.extend_from_slice(&bag.to_le_bytes());
        }
        let mut pgen = Vec::new();
        let mut pbag = Vec::new();
        zone(&mut pgen, &mut pbag, &[(GEN_INSTRUMENT, 0)]);
        zone(&mut pgen, &mut pbag, &[(GEN_INSTRUMENT, 1)]);
        zone(&mut pgen, &mut pbag, &[]);
        pgen.extend_from_slice(&[0; 4]);
        let mut phdr = Vec::new();
        for (n, prog, bank, bag) in [
            ("Flute", 73u16, 0u16, 0u16),
            ("Kit", 0, 128, 1),
            ("EOP", 0, 0, 2),
        ] {
            phdr.extend(name(n, 20));
            for v in [prog, bank, bag] {
                phdr.extend_from_slice(&v.to_le_bytes());
            }
            phdr.extend_from_slice(&[0; 12]);
        }
        let body = [
            list_chunk(b"INFO", &[chunk(b"ifil", &[2, 0, 1, 0])]),
            list_chunk(b"sdta", &[chunk(b"smpl", &smpl)]),
            list_chunk(
                b"pdta",
                &[
                    chunk(b"phdr", &phdr),
                    chunk(b"pbag", &pbag),
                    chunk(b"pmod", &[0; 10]),
                    chunk(b"pgen", &pgen),
                    chunk(b"inst", &inst),
                    chunk(b"ibag", &ibag),
                    chunk(b"imod", &[0; 10]),
                    chunk(b"igen", &igen),
                    chunk(b"shdr", &shdr),
                ],
            ),
        ]
        .concat();
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
        out.extend_from_slice(b"sfbk");
        out.extend_from_slice(&body);
        out
    }

    fn want(bank: u16, program: u16, keys: Option<Vec<u8>>) -> Want {
        Want {
            bank,
            program,
            keys,
        }
    }

    #[test]
    fn a_kit_keeps_only_the_keys_asked_for() {
        let f = font();
        assert!(rustysynth::SoundFont::new(&mut std::io::Cursor::new(&f)).is_ok());
        let cut = subset(&f, &[want(128, 0, Some(vec![38]))]).unwrap();
        let sf = rustysynth::SoundFont::new(&mut std::io::Cursor::new(&cut)).unwrap();
        assert_eq!(sf.get_presets().len(), 1);
        assert_eq!(sf.get_sample_headers().len(), 1, "only the snare's sample");
        assert_eq!(sf.get_sample_headers()[0].get_name(), "s2");
        // Its points: the third sample's, from the start of the data.
        let data = sf.get_wave_data();
        assert_eq!(data[0], 300);
        assert_eq!(data[29], 329);
        assert!(cut.len() < f.len());
    }

    #[test]
    fn presets_keep_their_instruments_and_samples() {
        let f = font();
        let cut = subset(&f, &[want(0, 73, None), want(128, 0, None)]).unwrap();
        let sf = rustysynth::SoundFont::new(&mut std::io::Cursor::new(&cut)).unwrap();
        assert_eq!(sf.get_presets().len(), 2);
        assert_eq!(sf.get_instruments().len(), 2);
        assert_eq!(sf.get_sample_headers().len(), 3);
        let s = &sf.get_sample_headers()[1];
        assert_eq!((s.get_start(), s.get_end()), (10 + 46, 10 + 46 + 20));
        assert_eq!(s.get_start_loop(), s.get_start() + 1);
    }

    #[test]
    fn a_preset_not_there_is_an_error() {
        assert!(subset(&font(), &[want(0, 1, None)]).is_err());
        assert!(subset(b"RIFF....nope", &[]).is_err());
    }
}

/// The presets a set of standard MIDI files plays, each with the keys struck: per file, every
/// program a channel chooses (bank 0, General MIDI's melodic bank; program 0 for a channel that
/// plays without choosing one; on channel 10 the drum kit's, bank 128) with all the keys struck on
/// that channel in that file. Only the zones of those keys are kept ([`subset`]).
pub fn wanted_by_midi(files: &[Vec<u8>]) -> Result<Vec<Want>, String> {
    use std::collections::BTreeMap;
    let mut wanted: BTreeMap<(u16, u16), BTreeSet<u8>> = BTreeMap::new();
    for f in files {
        if f.get(..4) != Some(b"MThd") || f.len() < 14 {
            return Err("not a standard MIDI file".into());
        }
        let tracks = u16::from_be_bytes([f[10], f[11]]);
        let mut at = 8 + u32::from_be_bytes(f[4..8].try_into().unwrap()) as usize;
        // Per channel: the programs chosen and the keys struck, in this file.
        let mut programs: [BTreeSet<u16>; 16] = Default::default();
        let mut keys: [BTreeSet<u8>; 16] = Default::default();
        for _ in 0..tracks {
            let head = f.get(at..at + 8).ok_or("a track runs past the file")?;
            let len = u32::from_be_bytes(head[4..8].try_into().unwrap()) as usize;
            let t = f
                .get(at + 8..at + 8 + len)
                .ok_or("a track runs past the file")?;
            at += 8 + len;
            let (mut i, mut status) = (0usize, 0u8);
            let vlq = |i: &mut usize| -> usize {
                let mut v = 0usize;
                while let Some(&b) = t.get(*i) {
                    *i += 1;
                    v = (v << 7) | usize::from(b & 0x7f);
                    if b < 0x80 {
                        break;
                    }
                }
                v
            };
            while i < t.len() {
                vlq(&mut i);
                let Some(&b) = t.get(i) else { break };
                if b & 0x80 != 0 {
                    status = b;
                    i += 1;
                }
                match status {
                    0xff => {
                        i += 1;
                        let n = vlq(&mut i);
                        i += n;
                    }
                    0xf0 | 0xf7 => {
                        let n = vlq(&mut i);
                        i += n;
                    }
                    _ => {
                        let ch = usize::from(status & 15);
                        let d0 = t.get(i).copied().unwrap_or(0);
                        match status & 0xf0 {
                            0xc0 => {
                                programs[ch].insert(u16::from(d0));
                                i += 1;
                            }
                            0xd0 => i += 1,
                            0x90 => {
                                if t.get(i + 1).copied().unwrap_or(0) > 0 {
                                    keys[ch].insert(d0);
                                }
                                i += 2;
                            }
                            _ => i += 2,
                        }
                    }
                }
            }
        }
        for ch in 0..16 {
            if keys[ch].is_empty() {
                continue;
            }
            let bank = if ch == 9 { 128 } else { 0 };
            if programs[ch].is_empty() {
                programs[ch].insert(0);
            }
            for &p in &programs[ch] {
                wanted
                    .entry((bank, p))
                    .or_default()
                    .extend(keys[ch].iter().copied());
            }
        }
    }
    Ok(wanted
        .into_iter()
        .map(|((bank, program), keys)| Want {
            bank,
            program,
            keys: Some(keys.into_iter().collect()),
        })
        .collect())
}

#[cfg(test)]
mod midi_tests {
    use super::*;

    #[test]
    fn the_presets_of_a_midi_file() {
        // One track: program 47 on channel 1, a note there, a drum note 36 on channel 10.
        let track: Vec<u8> = vec![
            0x00, 0xc0, 47, 0x00, 0x90, 60, 100, 0x00, 0x99, 36, 90, 0x00, 0xff, 0x2f, 0x00,
        ];
        let mut f = b"MThd".to_vec();
        f.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 0, 96]);
        f.extend_from_slice(b"MTrk");
        f.extend_from_slice(&(track.len() as u32).to_be_bytes());
        f.extend_from_slice(&track);
        let w = wanted_by_midi(&[f]).unwrap();
        assert_eq!(
            w,
            [
                Want {
                    bank: 0,
                    program: 47,
                    keys: Some(vec![60])
                },
                Want {
                    bank: 128,
                    program: 0,
                    keys: Some(vec![36])
                }
            ]
        );
    }
}
