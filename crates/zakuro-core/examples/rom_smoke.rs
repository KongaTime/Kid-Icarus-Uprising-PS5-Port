use std::path::PathBuf;
use zakuro_core::{loader, Config, FrameOutcome};
use zakuro_fs::Title;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("expected a ROM path")?);
    let data_dir = PathBuf::from(
        std::env::args_os()
            .nth(2)
            .ok_or("expected a data directory")?,
    );
    std::fs::create_dir_all(&data_dir)?;

    let mapped = Title::load(&path)?;
    let streamed = Title::load_streamed(&path)?;
    assert_eq!(streamed.program_id(), 0x0004_0000_0003_0100);
    assert_eq!(streamed.image().len(), mapped.image().len());
    assert!(streamed.image().mapped_data().is_none());
    assert_eq!(streamed.exheader_bytes(), mapped.exheader_bytes());
    assert_eq!(streamed.code()?, mapped.code()?);
    let streamed_fs = streamed.romfs.as_ref().ok_or("missing streamed RomFS")?;
    let mapped_fs = mapped.romfs.as_ref().ok_or("missing mapped RomFS")?;
    let count = streamed_fs.count_entries();
    assert_eq!(count, mapped_fs.count_entries());
    let mut entries = vec![streamed_fs.root()?];
    let mut sampled = 0;
    while let Some(directory) = entries.pop() {
        for (_, file) in streamed_fs.files(&directory) {
            let offset = file.data_size.saturating_sub(64);
            let expected = mapped
                .read_romfs(&file, offset, 64)
                .ok_or("mapped RomFS read failed")?;
            let actual = streamed
                .read_romfs(&file, offset, 64)
                .ok_or("streamed RomFS read failed")?;
            assert_eq!(actual, expected);
            sampled += 1;
        }
        entries.extend(
            streamed_fs
                .subdirs(&directory)
                .into_iter()
                .map(|(_, dir)| dir),
        );
    }
    assert!(sampled > 0);
    println!("Matched executable and sampled all {sampled} RomFS files");
    drop(mapped);
    drop(streamed);

    let mut system = loader::load_streamed(
        &path,
        Config {
            data_dir: Some(data_dir),
            kiu_60fps: std::env::var_os("ZAKURO_TEST_60FPS").is_some(),
            ..Config::default()
        },
    )?;
    for frame in 0..300 {
        if !matches!(system.run_frame(), FrameOutcome::Completed) {
            return Err(format!("guest exited or faulted at frame {frame}").into());
        }
    }
    println!("Ran 300 guest frames from the streamed ROM in place");
    Ok(())
}
