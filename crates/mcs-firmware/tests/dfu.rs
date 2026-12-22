//! Installing a bootloader through the STM32's DFU mode, against the fake chip (fake_dfu.rs, which
//! follows AN3156): what reaches the flash, what is checked, what happens when something fails.

use std::sync::atomic::{AtomicBool, Ordering};

use mcs_firmware::bootloader::FlashStage;
use mcs_firmware::dfu::{self, FLASH_BASE, MAX_BOOTLOADER};
use mcs_firmware::fake_dfu::FakeDfu;

/// A bootloader-like image: a stack pointer in RAM, a reset handler inside it, then bytes that
/// differ from the fake's old flash.
fn bootloader(len: usize) -> Vec<u8> {
    let mut v: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
    v[..4].copy_from_slice(&0x2002_0000u32.to_le_bytes());
    v[4..8].copy_from_slice(&(FLASH_BASE + 0x201).to_le_bytes());
    v
}

fn install(chip: &mut FakeDfu, image: &[u8]) -> Result<Vec<FlashStage>, mcs_firmware::bootloader::Failure> {
    let target = chip.target.clone();
    let mut stages = Vec::new();
    dfu::install(chip, &target, image, &AtomicBool::new(false), &mut |s, _, _| {
        if stages.last() != Some(&s) {
            stages.push(s)
        }
    })
    .map(|_| stages)
}

fn wrote_anything(chip: &FakeDfu) -> bool {
    chip.log
        .iter()
        .any(|l| l.starts_with("erase") || l.starts_with("write") || l.starts_with("mass"))
}

#[test]
fn installs_reads_back_and_starts_it() {
    let mut chip = FakeDfu::new();
    let image = bootloader(40_000);
    let stages = install(&mut chip, &image).unwrap();
    use FlashStage::*;
    assert_eq!(stages, vec![Identify, Erase, Program, Verify, Boot]);
    assert_eq!(chip.at(FLASH_BASE, image.len()), &image[..]);
    // Padded to 32 bytes with erased flash; the rest of the erased pages is blank, the pages
    // after them untouched.
    let padded = dfu::padded(&image).len();
    assert_eq!(padded, 40_000usize.div_ceil(32) * 32);
    assert!(chip.at(FLASH_BASE + image.len() as u32, 48 * 1024 - image.len()).iter().all(|&b| b == 0xFF));
    assert!(chip.at(FLASH_BASE + 48 * 1024, 16 * 1024).iter().all(|&b| b == 0x5A));
    // Only the three 16 KiB pages it covers were erased; it left DFU at the start of flash.
    let erases: Vec<_> = chip.log.iter().filter(|l| l.starts_with("erase")).cloned().collect();
    assert_eq!(erases, ["erase 0x08000000", "erase 0x08004000", "erase 0x08008000"]);
    assert_eq!(chip.left, Some(FLASH_BASE));
    // Every write and read was addressed on its own (block 2 after Set Address).
    assert!(chip.log.iter().any(|l| l == "write 0x08000800 2048"));
    assert!(chip.log.iter().any(|l| l == "read 0x08009800 1088"));
    // Never: mass erase, read unprotect.
    assert!(!chip.log.iter().any(|l| l == "mass erase" || l == "unprotect"));
}

#[test]
fn refuses_before_touching_the_chip() {
    for (image, why) in [
        (b":020000040800F2".to_vec(), "HEX"),
        (br#"{"board_id": 140}"#.to_vec(), ".apj"),
        (bootloader(MAX_BOOTLOADER + 64), "larger"),
        (
            {
                let mut v = bootloader(4096);
                v[4..8].copy_from_slice(&0x0802_0201u32.to_le_bytes());
                v
            },
            "start address",
        ),
    ] {
        let mut chip = FakeDfu::new();
        let e = install(&mut chip, &image).unwrap_err();
        assert_eq!(e.stage, FlashStage::Identify);
        assert!(!e.erased);
        assert!(e.message.contains(why), "{}", e.message);
        assert!(e.message.contains("Nothing was written"));
        assert!(!wrote_anything(&chip));
    }
    // A chip whose flash isn't where STM32 flash is.
    let mut chip = FakeDfu::new();
    chip.target.address = 0x0000_0000;
    let target = chip.target.clone();
    let e = dfu::install(&mut chip, &target, &bootloader(1024), &AtomicBool::new(false), &mut |_, _, _| {}).unwrap_err();
    assert!(e.message.contains("not an STM32"));
    assert!(!wrote_anything(&chip));
}

#[test]
fn read_protected_chip_is_left_alone() {
    let mut chip = FakeDfu::new();
    chip.read_protected = true;
    let old = chip.flash.clone();
    let e = install(&mut chip, &bootloader(2048)).unwrap_err();
    assert_eq!(e.stage, FlashStage::Erase);
    assert!(e.message.contains("read-protected"), "{}", e.message);
    assert_eq!(chip.flash, old);
    assert!(!chip.log.iter().any(|l| l == "unprotect" || l == "mass erase"));
    assert_eq!(chip.left, None);
}

#[test]
fn a_mismatch_never_leaves_dfu() {
    let mut chip = FakeDfu::new();
    chip.flip_bit_at = Some(5000);
    let e = install(&mut chip, &bootloader(8192)).unwrap_err();
    assert_eq!(e.stage, FlashStage::Verify);
    assert!(e.message.contains("byte 5000"), "{}", e.message);
    assert!(e.message.contains("DFU mode again"));
    assert_eq!(chip.left, None);
}

#[test]
fn unplugged_or_failed_erase_says_what_to_do() {
    let mut chip = FakeDfu::new();
    chip.unplug_after_writes = Some(3);
    let e = install(&mut chip, &bootloader(20_000)).unwrap_err();
    assert_eq!(e.stage, FlashStage::Program);
    assert!(e.erased);
    assert!(e.message.contains("install it again"), "{}", e.message);

    let mut chip = FakeDfu::new();
    chip.fail_erase = true;
    let e = install(&mut chip, &bootloader(2048)).unwrap_err();
    assert_eq!(e.stage, FlashStage::Erase);
    assert!(e.message.contains("could not erase"), "{}", e.message);
    assert!(!chip.log.iter().any(|l| l.starts_with("write")));
}

#[test]
fn starts_from_an_error_state_and_cancels() {
    // A chip left in dfuERROR by an earlier tool is cleared first.
    let mut chip = FakeDfu::new();
    chip.state = dfu::State::DfuError;
    chip.status = dfu::Status::ErrUnknown;
    install(&mut chip, &bootloader(1024)).unwrap();
    assert_eq!(chip.log.first().map(String::as_str), Some("clrstatus"));

    // Cancelled before the erase: nothing written.
    let mut chip = FakeDfu::new();
    let target = chip.target.clone();
    let e = dfu::install(&mut chip, &target, &bootloader(1024), &AtomicBool::new(true), &mut |_, _, _| {}).unwrap_err();
    assert!(!e.erased && e.message.starts_with("Cancelled"));
    assert!(!wrote_anything(&chip));

    // Cancelled as the erase starts, before its first page: nothing erased either.
    let mut chip = FakeDfu::new();
    let target = chip.target.clone();
    let cancel = AtomicBool::new(false);
    let e = dfu::install(&mut chip, &target, &bootloader(1024), &cancel, &mut |s, _, _| {
        if s == FlashStage::Erase {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap_err();
    assert!(
        !e.erased && e.stage == FlashStage::Erase && e.message.contains("Nothing was written"),
        "{}",
        e.message
    );
    assert!(!wrote_anything(&chip));

    // Cancelled while writing: erased, stays in DFU.
    let mut chip = FakeDfu::new();
    let target = chip.target.clone();
    let cancel = AtomicBool::new(false);
    let e = dfu::install(&mut chip, &target, &bootloader(20_000), &cancel, &mut |s, done, _| {
        if s == FlashStage::Program && done >= 4096 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap_err();
    assert!(e.erased && e.stage == FlashStage::Program);
    assert_eq!(chip.left, None);
}

#[test]
fn installing_again_after_a_failure_works() {
    let mut chip = FakeDfu::new();
    chip.flip_bit_at = Some(100);
    let image = bootloader(4096);
    assert!(install(&mut chip, &image).is_err());
    chip.flip_bit_at = None;
    install(&mut chip, &image).unwrap();
    assert_eq!(chip.at(FLASH_BASE, image.len()), &image[..]);
}
