// SPDX-License-Identifier: MIT
//! `sf2-subset IN.sf2 OUT.sf2 FILE.MID...`: the SoundFont cut down to the presets the MIDI files
//! play (`rc_hle::sf2`), as the music's built-in SoundFont is made from GeneralUser GS and the
//! game's 23 pieces (docs/DEVELOPMENT.md, "The music's SoundFont").

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, midis @ ..] = &args[..] else {
        eprintln!("usage: sf2-subset IN.sf2 OUT.sf2 FILE.MID...");
        std::process::exit(2);
    };
    let run = || -> Result<(usize, usize, usize), String> {
        let font = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
        let files = midis
            .iter()
            .map(|m| std::fs::read(m).map_err(|e| format!("{m}: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let want = rc_hle::sf2::wanted_by_midi(&files)?;
        for w in &want {
            match &w.keys {
                Some(k) => println!("bank {:3} program {:3} keys {k:?}", w.bank, w.program),
                None => println!("bank {:3} program {:3}", w.bank, w.program),
            }
        }
        let cut = rc_hle::sf2::subset(&font, &want)?;
        std::fs::write(output, &cut).map_err(|e| format!("{output}: {e}"))?;
        Ok((want.len(), font.len(), cut.len()))
    };
    match run() {
        Ok((n, from, to)) => println!("{n} presets: {from} bytes -> {to} bytes ({output})"),
        Err(e) => {
            eprintln!("sf2-subset: {e}");
            std::process::exit(1);
        }
    }
}
