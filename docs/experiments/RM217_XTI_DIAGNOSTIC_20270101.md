# RM-217 diagnostic continuation — 1 January 2027

The separate target is Nokia 6300 RM-217, not RM-614. Restore the previously unmerged register-context diagnostics and label verified XTI-related register locations in strict MMIO fault reports. Neither change creates a device, maps missing MMIO, or returns invented ready status.

With the exact locally supplied historical 07.30 archive, existing validation found MCU and IMAGE consistent; the PPM file is internally intact but its VPL CRC disagrees, as previously observed. That discrepancy is separate from the MCU-only diagnostic path.

Strict NOLO execution reproducibly stops at the missing XTI-related write at 0x20050004 after 26 retired instructions. NOLO, PRIMAPP, MCUSW and UPDAPP independently refer to this physical trace-related block or its mapped alias. The precise register semantics are unknown; do not treat it as generic RAM. Relaxed diagnostic fallback reproduces the later BSE alias-zero collision and reset request, not a successful boot.

Actual probe validation: 26/26 Rust release tests, 25/25 Python tests; strict stop unchanged and all 27 historical ASIC events reproduced with restored register context. No guest runtime progression, boot or device acceptance claimed. Next: establish exact XTI register behavior and later BSE mapping from documented hardware or independent evidence.
