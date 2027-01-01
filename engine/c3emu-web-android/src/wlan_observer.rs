//! Optional read-only research capture. Does not determine electrical
//! boundaries or provide any device behavior. Never retain payload streams.
const DATA: u32 = 0x088D_0008;
const IOCR2: u32 = 0x088D_103C;
const GPIO_POWER: u32 = 0x088C_E014;
const GPIO_MASK: u32 = 0x088C_E030;
const GPIO_STATUS: u32 = 0x088C_E050;

pub const GPIO_ADDRESSES: [u64; 3] = [GPIO_POWER as u64, GPIO_MASK as u64, GPIO_STATUS as u64];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    count: u64,
    op: &'static str,
    address: u32,
    value: u32,
    pc: u32,
}

impl Row {
    fn parse(count: u64, line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        if parts.next()? != "io" {
            return None;
        }
        let op = match parts.next()? {
            "R1" => "R1", "R2" => "R2", "R4" => "R4",
            "W1" => "W1", "W2" => "W2", "W4" => "W4",
            _ => return None,
        };
        let address = u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok()?;
        if !matches!(address, DATA | IOCR2 | GPIO_POWER | GPIO_MASK | GPIO_STATUS)
            || parts.next()? != "="
        {
            return None;
        }
        let value = u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok()?;
        let pc = u32::from_str_radix(parts.next()?.strip_prefix("pc=0x")?, 16).ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self { count, op, address, value, pc })
    }

    fn json(self) -> String {
        format!(
            "[{},\"{}\",\"{:08X}\",\"{:08X}\",\"{:08X}\"]",
            self.count, self.op, self.address, self.value, self.pc
        )
    }
}

#[derive(Default)]
struct Capture<const FIRST: usize, const LAST: usize> {
    total: u64,
    first: Vec<Row>,
    // Distinct after-first tail. No duplicated rows even on a short capture.
    tail: Vec<Row>,
}

impl<const FIRST: usize, const LAST: usize> Capture<FIRST, LAST> {
    fn add(&mut self, row: Row) {
        self.total = self.total.saturating_add(1);
        if self.first.len() < FIRST {
            self.first.push(row);
        } else if LAST > 0 {
            if self.tail.len() == LAST {
                self.tail.remove(0);
            }
            self.tail.push(row);
        }
    }
    fn json(&self) -> String {
        let rows = self.first.iter().chain(self.tail.iter()).map(|row| row.json())
            .collect::<Vec<_>>().join(",");
        let missing = self.total.saturating_sub((self.first.len() + self.tail.len()) as u64);
        format!("{{\"total\":{},\"firstCount\":{},\"missing\":{},\"rows\":[{}]}}",
            self.total, self.first.len(), missing, rows)
    }
}

#[derive(Default)]
pub struct Observer {
    tx: Capture<4, 0>,
    rx: Capture<2, 0>,
    gpio: Capture<4, 4>,
    iocr: Capture<2, 2>,
}

impl Observer {
    /// Only reads the already-produced MMIO log. Does not alter it, the clock,
    /// interrupt controller, memory, devices, or guest register state.
    pub fn observe(&mut self, events: &[(u64, String)]) {
        for (count, line) in events {
            if let Some(row) = Row::parse(*count, line) {
                match row.address {
                    DATA if row.op.starts_with('W') => self.tx.add(row),
                    DATA => self.rx.add(row),
                    IOCR2 if row.op.starts_with('W') => self.iocr.add(row),
                    GPIO_POWER | GPIO_MASK | GPIO_STATUS => self.gpio.add(row),
                    _ => {}
                }
            }
        }
    }

    pub fn json(&self) -> String {
        format!(
            "{{\"tx\":{},\"rx\":{},\"gpio\":{},\"iocr2\":{}}}",
            self.tx.json(), self.rx.json(), self.gpio.json(), self.iocr.json()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(count: u64, op: &str, addr: u32, val: u32) -> (u64, String) {
        (count, format!("io {op} 0x{addr:08x} = 0x{val:x} pc=0x8073a842"))
    }

    #[test]
    fn keeps_initial_data_despite_poll_storm_and_does_not_mutate_log() {
        let mut rows = vec![event(0, "W2", DATA, 0xA004)];
        rows.extend((1..=32769).map(|i| event(i, "R1", 0x088D000C, 2)));
        rows.push(event(32770, "W1", IOCR2, 0x81));
        let saved = rows.clone();
        let mut observer = Observer::default();
        for chunk in rows.chunks(8192) {
            observer.observe(chunk);
        }
        assert_eq!(rows, saved);
        assert_eq!(observer.tx.total, 1);
        assert_eq!(observer.tx.first[0].value, 0xA004);
        assert_eq!(observer.rx.total, 0);
        assert_eq!(observer.iocr.total, 1);
        assert_eq!(observer.gpio.total, 0);
    }

    #[test]
    fn finite_first_and_tail_with_explicit_missing_count() {
        let mut observer = Observer::default();
        let rows = (0..100u64).flat_map(|i| [
            event(i, "W2", DATA, i as u32),
            event(i, "R2", DATA, i as u32),
            event(i, "W4", GPIO_MASK, i as u32),
            event(i, "W1", IOCR2, i as u32),
        ]).collect::<Vec<_>>();
        observer.observe(&rows);
        assert_eq!(observer.tx.first.len(), 4);
        assert!(observer.tx.tail.is_empty());
        assert_eq!(observer.rx.first.len(), 2);
        assert_eq!(observer.gpio.first.len(), 4);
        assert_eq!(observer.gpio.tail.len(), 4);
        assert_eq!(observer.gpio.first[0].count, 0);
        assert_eq!(observer.gpio.tail[0].count, 96);
        assert_eq!(observer.iocr.tail[1].count, 99);
        let json = observer.json();
        assert!(json.contains("\"missing\":96"));
        assert!(json.contains("\"missing\":98"));
        assert!(json.contains("\"missing\":92"));
    }

    #[test]
    fn malformed_and_unselected_rows_cannot_enter_capture() {
        let mut observer = Observer::default();
        observer.observe(&[
            event(0, "R1", IOCR2, 0x80),
            event(0, "W4", 0x088CE018, 1),
            event(0, "BAD", GPIO_POWER, 1),
            (0, "io W4 0x088ce014 = 0x1000000 pc=0x8075c7a6 extra".into()),
        ]);
        assert_eq!(observer.gpio.total, 0);
        assert_eq!(observer.iocr.total, 0);
    }
}
