use zakuro_fs::Title;

const PATCH: &str = include_str!("../../../kiu/patches/60fps.txt");

pub(crate) fn apply(title: &Title, code: &mut [u8]) -> Result<(), String> {
    if title.program_id() != crate::aim_mouse::PROGRAM_ID {
        return Err("the 60 FPS patch requires the USA release of Kid Icarus: Uprising".into());
    }

    let mut records = Vec::new();
    for line in PATCH.lines() {
        let words: Vec<_> = line
            .split_whitespace()
            .map(|word| u32::from_str_radix(word, 16))
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string())?;
        let [address, expected, replacement] = words[..] else {
            return Err("invalid bundled 60 FPS patch".into());
        };
        let offset = address
            .checked_sub(title.exheader.text.address)
            .ok_or_else(|| format!("60 FPS patch address {address:08X} precedes the executable"))?
            as usize;
        let original = code.get(offset..offset + 4).ok_or_else(|| {
            format!("60 FPS patch address {address:08X} is outside the executable")
        })?;
        if original != expected.to_le_bytes() {
            return Err(format!(
                "game code at {address:08X} differs from the supported USA build"
            ));
        }
        records.push((offset, replacement.to_le_bytes()));
    }
    for (offset, replacement) in records {
        code[offset..offset + 4].copy_from_slice(&replacement);
    }
    Ok(())
}
