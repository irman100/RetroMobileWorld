//! Optional numeric snapshot taken only at an existing diagnostic boundary.
//! No guest memory, payload, exception injection or extra guest execution.
use c3emu::{machine::Machine, uc::RegisterARM};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pc: Option<u64>,
    cpsr: Option<u64>,
    instructions: u64,
    wfi: u64,
    lcd_serial: u64,
    exception: Option<(u64, u32, u64)>,
}

impl Snapshot {
    pub fn from_machine(machine: &Machine<'_>) -> Self {
        let state = machine.st.borrow();
        Self {
            pc: machine.uc.reg_read(RegisterARM::PC).ok(),
            cpsr: machine.uc.reg_read(RegisterARM::CPSR).ok(),
            instructions: state.icount,
            wfi: state.soc.wfi_count,
            lcd_serial: state.panel.pixels_written,
            exception: state.exceptions.last().copied(),
        }
    }

    pub fn json(self, live: bool) -> String {
        fn hex(value: Option<u64>) -> String {
            value.map(|v| format!("\"{v:08X}\"")).unwrap_or_else(|| "null".into())
        }
        let exception = self.exception.map(|(i, kind, pc)| {
            format!("{{\"instructions\":{i},\"kind\":{kind},\"pc\":{}}}", hex(Some(pc)))
        }).unwrap_or_else(|| "null".into());
        format!(
            "{{\"source\":\"{}\",\"pc\":{},\"cpsr\":{},\"instructions\":{},\"wfi\":{},\"lcdSerial\":{},\"lastRecordedException\":{exception}}}",
            if live { "currentBoundary" } else { "lastAvailableBoundary" },
            hex(self.pc), hex(self.cpsr), self.instructions, self.wfi, self.lcd_serial,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_snapshot_is_read_only_and_exception_pc_is_preserved() {
        let mut m = Machine::new(0, c3emu::machine::parse_mmio_model(
            c3emu::machine::DEFAULT_MMIO_MODEL
        ).unwrap()).unwrap();
        m.uc.reg_write(RegisterARM::PC, 0x80130000).unwrap();
        m.st.borrow_mut().icount = 123;
        m.st.borrow_mut().exceptions.push((120, 1, 0x8073A842));
        let first = Snapshot::from_machine(&m);
        assert_eq!(first, Snapshot::from_machine(&m));
        assert_eq!(m.uc.reg_read(RegisterARM::PC).unwrap(), 0x80130000);
        assert_eq!(m.st.borrow().icount, 123);
        assert_eq!(m.st.borrow().exceptions.len(), 1);
        assert!(first.json(true).contains("\"pc\":\"8073A842\""));
        assert!(first.json(true).contains("\"source\":\"currentBoundary\""));
        assert!(first.json(false).contains("\"source\":\"lastAvailableBoundary\""));
    }
}
