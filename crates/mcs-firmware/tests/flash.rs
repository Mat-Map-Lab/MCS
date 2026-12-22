//! The whole update against the fake bootloader: what it writes when all goes well, and that it
//! never starts (or never erases) a board when something is wrong.

use std::sync::atomic::{AtomicBool, Ordering};

use mcs_firmware::apj::Apj;
use mcs_firmware::bootloader::{FlashStage, flash};
use mcs_firmware::fake::FakeBootloader;

const BOARD: u32 = 140;
const FLASH: u32 = 64 * 1024;

fn apj(board_id: u32, len: usize) -> Apj {
    Apj {
        board_id,
        board_revision: None,
        // Starts with a plausible vector table (stack pointer, entry point): never 0xFFFFFFFF.
        image: (0..len).map(|i| (i * 31 + 1) as u8).collect(),
        extf_image: None,
        summary: Some("TestBoard".into()),
        git_identity: None,
        usb_ids: Vec::new(),
    }
}

fn run(
    fake: &mut FakeBootloader,
    apj: &Apj,
) -> (
    Result<mcs_firmware::bootloader::BoardInfo, mcs_firmware::bootloader::Failure>,
    Vec<(FlashStage, u64, u64)>,
) {
    let mut seen = Vec::new();
    let r = flash(fake, apj, &AtomicBool::new(false), &mut |s, d, t| seen.push((s, d, t)));
    (r, seen)
}

#[test]
fn writes_verifies_and_boots() {
    // 10_001 bytes: not a multiple of 4 or of the chunk size.
    let file = apj(BOARD, 10_001);
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    let (r, seen) = run(&mut fake, &file);
    let board = r.unwrap();
    assert_eq!((board.board_id, board.flash_size, board.bl_rev), (BOARD, FLASH, 5));
    assert!(fake.booted);
    assert_eq!(&fake.flash[..10_001], &file.image[..]);
    assert!(fake.flash[10_001..].iter().all(|&b| b == 0xFF), "the rest is erased flash");
    let stages: Vec<FlashStage> = seen.iter().map(|s| s.0).fold(Vec::new(), |mut v, s| {
        if v.last() != Some(&s) {
            v.push(s);
        }
        v
    });
    use FlashStage::*;
    assert_eq!(stages, vec![Identify, Erase, Program, Verify, Boot]);
    let last = seen.iter().filter(|s| s.0 == Program).last().unwrap();
    assert_eq!((last.1, last.2), (10_004, 10_004));
}

#[test]
fn px4_bootloader_without_external_flash_question() {
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.extf_size = None;
    fake.bl_rev = 4;
    let (r, _) = run(&mut fake, &apj(BOARD, 4096));
    assert!(r.is_ok(), "{r:?}");
    assert!(fake.booted);
}

/// Checks that happen before anything is written: the old firmware is left as it was.
#[test]
fn refuses_before_erasing() {
    let cases: Vec<(Box<dyn Fn(&mut FakeBootloader)>, Apj, &str)> = vec![
        (Box::new(|_| {}), apj(BOARD + 1, 4096), "board id"),
        (Box::new(|_| {}), apj(BOARD, FLASH as usize + 1), "larger than the board"),
        (Box::new(|f| f.bl_rev = 2), apj(BOARD, 4096), "revision 2"),
        (Box::new(|f| f.bl_rev = 6), apj(BOARD, 4096), "revision 6"),
        (
            Box::new(|_| {}),
            Apj {
                extf_image: Some(vec![1, 2, 3, 4]),
                ..apj(BOARD, 4096)
            },
            "external flash",
        ),
        (
            Box::new(|_| {}),
            Apj {
                image: vec![0xFF; 4096],
                ..apj(BOARD, 4096)
            },
            "first word is empty",
        ),
    ];
    for (setup, file, why) in cases {
        let mut fake = FakeBootloader::new(BOARD, FLASH);
        setup(&mut fake);
        let old = fake.flash.clone();
        let (r, _) = run(&mut fake, &file);
        let e = r.unwrap_err();
        assert!(e.message.contains(why), "{why}: {}", e.message);
        assert!(!e.erased && e.message.contains("Nothing was written"), "{why}: {}", e.message);
        assert_eq!(e.stage, FlashStage::Identify);
        assert!(!fake.commands.contains(&0x23), "{why}: no erase");
        assert_eq!(fake.flash, old, "{why}: flash untouched");
    }
}

#[test]
fn crc_mismatch_never_boots() {
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.flip_bit_at = Some(5000);
    let (r, _) = run(&mut fake, &apj(BOARD, 8192));
    let e = r.unwrap_err();
    assert_eq!(e.stage, FlashStage::Verify);
    assert!(e.erased && e.message.contains("does not match"), "{}", e.message);
    assert!(!fake.commands.contains(&0x30), "no BOOT after a bad CRC");
    assert!(!fake.booted && !fake.bootable(), "the board stays in its bootloader");
}

#[test]
fn unplugged_mid_write_leaves_the_board_in_its_bootloader() {
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.disconnect_after_chunks = Some(10);
    let (r, _) = run(&mut fake, &apj(BOARD, 8192));
    let e = r.unwrap_err();
    assert_eq!(e.stage, FlashStage::Program);
    assert!(e.message.contains("disconnected") && e.message.contains("flash it again"), "{}", e.message);
    assert!(!fake.booted && !fake.bootable());
}

#[test]
fn failed_erase_stops() {
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.fail_erase = true;
    let (r, _) = run(&mut fake, &apj(BOARD, 8192));
    let e = r.unwrap_err();
    assert_eq!(e.stage, FlashStage::Erase);
    assert!(e.erased && e.message.contains("may be gone"), "{}", e.message);
    assert!(!fake.commands.contains(&0x27), "nothing programmed after a failed erase");

    // No answer: it may have erased, which is said as such.
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.silent_erase = true;
    let e = run(&mut fake, &apj(BOARD, 8192)).0.unwrap_err();
    assert!(e.erased && e.message.contains("may be gone"), "{}", e.message);

    // Refused: nothing was erased.
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.refuse_erase = true;
    let e = run(&mut fake, &apj(BOARD, 8192)).0.unwrap_err();
    assert!(!e.erased && e.message.contains("Nothing was written"), "{}", e.message);
}

#[test]
fn cancel_before_and_during() {
    // Before: nothing touched.
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    let r = flash(&mut fake, &apj(BOARD, 8192), &AtomicBool::new(true), &mut |_, _, _| {});
    let e = r.unwrap_err();
    assert!(!e.erased && !fake.erased);

    // As the erase is announced: still nothing touched.
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    let cancel = AtomicBool::new(false);
    let r = flash(&mut fake, &apj(BOARD, 8192), &cancel, &mut |s, _, _| {
        if s == FlashStage::Erase {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    let e = r.unwrap_err();
    assert!(!e.erased && e.message.contains("Nothing was written"), "{}", e.message);
    assert!(!fake.commands.contains(&0x23), "no erase");

    // During: stays in its bootloader.
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    let cancel = AtomicBool::new(false);
    let r = flash(&mut fake, &apj(BOARD, 8192), &cancel, &mut |s, d, _| {
        if s == FlashStage::Program && d >= 2000 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    let e = r.unwrap_err();
    assert_eq!(e.stage, FlashStage::Program);
    assert!(e.erased && !fake.booted && !fake.bootable());
}

#[test]
fn flashing_again_after_a_failure_works() {
    let file = apj(BOARD, 8192);
    let mut fake = FakeBootloader::new(BOARD, FLASH);
    fake.flip_bit_at = Some(100);
    assert!(run(&mut fake, &file).0.is_err());
    let (r, _) = run(&mut fake, &file);
    assert!(r.is_ok(), "{r:?}");
    assert!(fake.booted);
    assert_eq!(&fake.flash[..8192], &file.image[..]);
}
