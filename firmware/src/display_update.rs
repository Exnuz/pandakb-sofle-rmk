//! Local display animation; BLE still carries only actual WPM changes.
pub struct SmoothWpm{start:u16,target:u16,changed:u64}
impl SmoothWpm{
 pub const fn new()->Self{Self{start:0,target:0,changed:0}}
 pub fn value(&self,now:u64)->u16{let elapsed=now.saturating_sub(self.changed).min(200)as i64;let value=self.start as i64+(self.target as i64-self.start as i64)*elapsed/200;value as u16}
 pub fn update(&mut self,target:u16,now:u64)->u16{if target!=self.target{self.start=self.value(now);self.target=target;self.changed=now;}self.value(now)}
}
pub struct History{pub samples:[u8;30],last:Option<u64>}
impl History{
 pub const fn new()->Self{Self{samples:[0;30],last:None}}
 pub fn update(&mut self,now:u64,wpm:u16){
  let Some(last)=self.last else{self.last=Some(now);return;};let steps=now.saturating_sub(last)/2000;if steps==0{return;}
  self.last=Some(last+steps*2000);
  if steps>=30{self.samples.fill(0);}else{self.samples.copy_within(steps as usize..30,0);self.samples[30-steps as usize..].fill(0);}
  self.samples[29]=wpm.min(255)as u8;
 }
 pub fn live(&self,wpm:u16)->[u8;30]{let mut out=self.samples;out[29]=wpm.min(255)as u8;out}
}
/// Exclusive end; one SSD1306 page is 128 physical columns.
pub fn dirty_span(previous:&[u8],next:&[u8],force:bool)->Option<(usize,usize)>{
 assert_eq!(previous.len(),128);assert_eq!(next.len(),128);
 if force{return Some((0,128));}
 let start=previous.iter().zip(next).position(|(a,b)|a!=b)?;
 let end=previous.iter().zip(next).rposition(|(a,b)|a!=b).unwrap()+1;
 Some((start,end))
}

pub const PAGE_COLUMNS: usize = 128;
pub const PAGE_COMMAND_BYTES: usize = 6;
pub const DATA_CHUNK_BYTES: usize = 16;
pub const MAX_DIRTY_RUNS: usize = PAGE_COLUMNS / 2;
pub const MAX_SPAN_GROUPS: usize = 16;

/// Bytes submitted to TWIM and number of writes. Each write also transmits one
/// I2C address byte. ACK bits/start/stop timing and software overhead are not
/// measured here; this is a deterministic byte-cost model, not a power claim.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferCost {
    pub write_bytes: u16,
    pub transactions: u16,
}
impl TransferCost {
    pub fn span(columns: usize) -> Self {
        assert!((1..=PAGE_COLUMNS).contains(&columns));
        let chunks = columns.div_ceil(DATA_CHUNK_BYTES);
        Self {
            // Command control byte + six commands, then one control byte per
            // <=16-byte data write. This matches the physical adapter in ui.rs.
            write_bytes: (1 + PAGE_COMMAND_BYTES + columns + chunks) as u16,
            transactions: (1 + chunks) as u16,
        }
    }
    pub fn bus_bytes(self) -> u16 { self.write_bytes + self.transactions }
    pub fn plus(self, other: Self) -> Self {
        Self { write_bytes: self.write_bytes + other.write_bytes,
               transactions: self.transactions + other.transactions }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span { pub start: u8, pub end: u8 }
impl Span {
    pub fn cost(self) -> TransferCost { TransferCost::span((self.end - self.start) as usize) }
    pub fn page_command(self, page: u8) -> [u8; PAGE_COMMAND_BYTES] {
        [0x21, self.start, self.end - 1, 0x22, page, page]
    }
}

/// A 128-column page has at most 64 contiguous changed runs. Small gaps are
/// merged before DP; under the current wire model at most 16 groups remain.
pub struct SpanPlan {
    spans: [Span; MAX_SPAN_GROUPS], len: u8,
    dirty_runs: u8, candidate_groups: u8,
}
impl SpanPlan {
    fn new() -> Self { Self { spans: [Span { start: 0, end: 0 }; MAX_SPAN_GROUPS], len: 0, dirty_runs: 0, candidate_groups: 0 } }
    fn push(&mut self, span: Span) {
        self.spans[self.len as usize] = span;
        self.len += 1;
    }
    pub fn spans(&self) -> &[Span] { &self.spans[..self.len as usize] }
    pub fn dirty_runs(&self) -> u8 { self.dirty_runs }
    pub fn candidate_groups(&self) -> u8 { self.candidate_groups }
    pub fn candidate_evaluations(&self) -> u16 {
        let count = self.candidate_groups as u16;
        if count <= 1 { 0 } else { count * (count + 1) / 2 }
    }
    pub fn cost(&self) -> TransferCost {
        self.spans().iter().fold(TransferCost::default(), |cost, span| cost.plus(span.cost()))
    }
}

/// Minimum estimated I2C-byte partition of changed columns. Splitting pays for
/// every page command/control/address byte and for 16-byte chunk boundaries.
/// Keep the old single span on a tie, avoiding extra transactions for no saving.
pub fn dirty_spans(previous: &[u8], next: &[u8], force: bool) -> SpanPlan {
    let mut plan = SpanPlan::new();
    let Some((first, last)) = dirty_span(previous, next, force) else { return plan; };
    let single = Span { start: first as u8, end: last as u8 };
    if force { plan.push(single); return plan; }
    let mut groups = [Span { start: 0, end: 0 }; MAX_SPAN_GROUPS];
    let mut count = 0;
    let mut column = first;
    while column < last {
        if previous[column] == next[column] { column += 1; continue; }
        let start = column;
        while column < last && previous[column] != next[column] { column += 1; }
        plan.dirty_runs += 1;
        // Merging two spans across <=6 unchanged columns cannot cost more:
        // a separate command costs 8 bus bytes, whereas merging adds <=6 data
        // bytes and at most one extra control/address pair (2 bytes). This is
        // valid for any span lengths, including 16-byte chunk boundaries.
        if count != 0 && start - groups[count - 1].end as usize <= 6 {
            groups[count - 1].end = column as u8;
        } else {
            assert!(count < MAX_SPAN_GROUPS, "OLED span-group bound exceeded");
            groups[count] = Span { start: start as u8, end: column as u8 };
            count += 1;
        }
    }
    plan.candidate_groups = count as u8;
    if count == 1 { plan.push(single); return plan; }
    // At most 64 original runs; after the safe merges there are at most 16
    // groups (one changed column + >=7 gap columns each), so <=136 candidates.
    let mut best = [0u16; MAX_SPAN_GROUPS + 1];
    let mut starts = [0u8; MAX_SPAN_GROUPS + 1];
    let mut runs = [0u8; MAX_SPAN_GROUPS + 1];
    for end in 1..=count {
        best[end] = u16::MAX;
        for start in 0..end {
            let length = (groups[end - 1].end - groups[start].start) as usize;
            let cost = best[start] + TransferCost::span(length).bus_bytes();
            let run_count = runs[start] + 1;
            if cost < best[end] || (cost == best[end] && run_count < runs[end]) {
                best[end] = cost;
                starts[end] = start as u8;
                runs[end] = run_count;
            }
        }
    }
    if best[count] >= single.cost().bus_bytes() { plan.push(single); return plan; }
    let mut end = count;
    while end != 0 {
        let start = starts[end] as usize;
        plan.push(Span { start: groups[start].start, end: groups[end - 1].end });
        end = start;
    }
    plan.spans[..plan.len as usize].reverse();
    plan
}
