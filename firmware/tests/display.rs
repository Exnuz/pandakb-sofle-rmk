use super::display_update::*;

fn checked_page(previous: &[u8; 128], next: &[u8; 128], force: bool) -> SpanPlan {
 let plan=dirty_spans(previous,next,force);
 let baseline=dirty_span(previous,next,force).map_or(TransferCost::default(),|(start,end)|TransferCost::span(end-start));
 let mut applied=if force{[0x69;128]}else{*previous};
 let mut cost=TransferCost::default();let mut end=0;
 for span in plan.spans(){
  assert!(span.start<span.end&&span.end<=128&&span.start as usize>=end);
  assert_eq!(span.page_command(2),[0x21,span.start,span.end-1,0x22,2,2]);
  let bytes=&next[span.start as usize..span.end as usize];
  // Count the writes the adapter actually constructs, independently of cost().
  cost.write_bytes+=1+span.page_command(2).len()as u16;cost.transactions+=1;
  for chunk in bytes.chunks(16){cost.write_bytes+=1+chunk.len()as u16;cost.transactions+=1;}
  applied[span.start as usize..span.end as usize].copy_from_slice(bytes);end=span.end as usize;
 }
 assert_eq!(applied,*next,"Planned writes must reconstruct the target page");
 assert_eq!(cost,plan.cost());assert!(cost.bus_bytes()<=baseline.bus_bytes());
 assert!(plan.dirty_runs()as usize<=MAX_DIRTY_RUNS&&plan.candidate_groups()as usize<=MAX_SPAN_GROUPS&&plan.candidate_evaluations()<=136);
 if plan.spans().len()>1{assert!(cost.bus_bytes()<baseline.bus_bytes(),"Extra runs require a strict byte saving");}
 if force{assert_eq!(plan.spans(),&[Span{start:0,end:128}]);}
 plan
}

fn checked_frame(previous:&[u8;512],next:&[u8;512],force:bool)->(TransferCost,TransferCost,usize,u64,u8){
 let mut baseline=TransferCost::default();let mut selected=TransferCost::default();let mut split_pages=0;let mut candidates=0;let mut max_runs=0;
 let mut applied=if force{[0x69;512]}else{*previous};
 for page in 0..4{
  let base=page*128;let old=previous[base..base+128].try_into().unwrap();let target=next[base..base+128].try_into().unwrap();
  let plan=checked_page(old,target,force);
  if let Some((start,end))=dirty_span(old,target,force){baseline=baseline.plus(TransferCost::span(end-start));}
  selected=selected.plus(plan.cost());split_pages+=usize::from(plan.spans().len()>1);
  candidates+=plan.candidate_evaluations()as u64;max_runs=max_runs.max(plan.dirty_runs());
  for span in plan.spans(){let start=base+span.start as usize;let end=base+span.end as usize;applied[start..end].copy_from_slice(&next[start..end]);}
 }
 assert_eq!(applied,*next);assert!(selected.bus_bytes()<=baseline.bus_bytes());
 (baseline,selected,split_pages,candidates,max_runs)
}

fn brute_min_cost(columns:&[usize])->u16{
 if columns.is_empty(){return 0;}
 let mut best=u16::MAX;
 for breaks in 0..(1usize<<(columns.len()-1)){
  let mut start=0;let mut cost=0;
  for index in 0..columns.len(){
   if index+1==columns.len()||breaks&(1<<index)!=0{cost+=TransferCost::span(columns[index]-columns[start]+1).bus_bytes();start=index+1;}
  }
  best=best.min(cost);
 }
 best
}

fn verify_spans(){
 let old=[0u8;128];
 assert!(checked_page(&old,&old,false).spans().is_empty());
 assert_eq!(checked_page(&old,&old,true).cost().bus_bytes(),152);
 // Every pair of positions, including chunk and page endpoints.
 for first in 0..128{for last in first..128{let mut next=old;next[first]=1;next[last]=2;checked_page(&old,&next,false);}}
 // Exhaust all partitions of all subsets of eight widely spaced columns.
 for mask in 0..256{
  let columns:Vec<_>=[0,1,15,16,31,64,111,127].into_iter().enumerate().filter_map(|(bit,column)|(mask&(1<<bit)!=0).then_some(column)).collect();
  let mut next=old;for &column in &columns{next[column]=255;}
  assert_eq!(checked_page(&old,&next,false).cost().bus_bytes(),brute_min_cost(&columns));
 }
 let mut next=old;next[0]=1;next[11]=1;assert_eq!(checked_page(&old,&next,false).spans().len(),1,"Equal wire-byte cost keeps one span");
 next[11]=0;next[12]=1;assert_eq!(checked_page(&old,&next,false).spans().len(),2);
 let alternating=core::array::from_fn(|i|if i%2==0{1}else{0});let plan=checked_page(&old,&alternating,false);
 assert_eq!((plan.dirty_runs(),plan.candidate_groups(),plan.candidate_evaluations()),(64,1,0));
 let sparse=core::array::from_fn(|i|if i%8==0{1}else{0});let plan=checked_page(&old,&sparse,false);
 assert_eq!((plan.dirty_runs(),plan.candidate_groups(),plan.candidate_evaluations()),(16,16,136));
 let mut rng=0x5eed1234u32;
 let mut random=||{rng^=rng<<13;rng^=rng>>17;rng^=rng<<5;rng};
 for case in 0..2048{
  let mut previous=[0;512];for byte in &mut previous{*byte=random()as u8;}
  let mut next=previous;
  for byte in &mut next{if random()&127<(case%129)as u32{*byte^=(random()as u8)|1;}}
  checked_frame(&previous,&next,false);
  if case%64==0{let (_,cost,_,_,_)=checked_frame(&previous,&next,true);assert_eq!(cost,TransferCost{write_bytes:572,transactions:36});}
 }
 // A failed transfer can leave arbitrary bytes on the panel. Force always
 // repairs the entire frame, independently of the previous committed image.
 let target=core::array::from_fn(|i|(i.wrapping_mul(73))as u8);
 checked_frame(&[0;512],&target,true);
 println!("PASS OLED spans: 8256 position pairs, exhaustive 8-column partitions, 2048 seeded 512-byte frames, exact packet cost, full refresh after partial writes");
}

#[derive(Default)]
struct Totals{write_bytes:u64,transactions:u64}
impl Totals{
 fn add(&mut self,cost:TransferCost){self.write_bytes+=cost.write_bytes as u64;self.transactions+=cost.transactions as u64;}
 fn bus_bytes(&self)->u64{self.write_bytes+self.transactions}
 fn json(&self)->String{format!(r#"{{"write_bytes":{},"transactions":{},"estimated_bus_bytes":{}}}"#,self.write_bytes,self.transactions,self.bus_bytes())}
}
fn trace(name:&str,frames:&[[u8;512]])->String{
 let mut before=Totals::default();let mut after=Totals::default();let mut changed=0;let mut split_pages=0;let mut candidates=0;let mut max_runs=0;
 for pair in frames.windows(2){let(old,new,splits,evaluations,runs)=checked_frame(&pair[0],&pair[1],false);before.add(old);after.add(new);changed+=usize::from(pair[0]!=pair[1]);split_pages+=splits;candidates+=evaluations;max_runs=max_runs.max(runs);}
 let saved=before.bus_bytes()-after.bus_bytes();
 let repeats=(4096/frames.len().saturating_sub(1).max(1)).max(32);
 let old_ns=host_bench(frames,repeats,false);let new_ns=host_bench(frames,repeats,true);
 format!(r#"{{"name":"{}","frame_transitions":{},"changed_frames":{},"multi_span_pages":{},"candidate_partitions":{},"max_changed_runs_per_page":{},"old":{},"new":{},"saved_bus_bytes":{},"saved_basis_points":{},"host_benchmark":{{"repeats":{},"planner_page_calls":{},"old_ns":{},"new_ns":{}}}}}"#,name,frames.len().saturating_sub(1),changed,split_pages,candidates,max_runs,before.json(),after.json(),saved,if before.bus_bytes()==0{0}else{saved*10000/before.bus_bytes()},repeats,repeats*changed*4,old_ns,new_ns)
}
fn host_bench(frames:&[[u8;512]],repeats:usize,multi:bool)->u128{
 let start=std::time::Instant::now();
 for _ in 0..repeats{for pair in frames.windows(2){if pair[0]==pair[1]{continue;}for page in 0..4{
  let base=page*128;let old=std::hint::black_box(&pair[0][base..base+128]);let next=std::hint::black_box(&pair[1][base..base+128]);
  if multi{std::hint::black_box(dirty_spans(old,next,false));}else{std::hint::black_box(dirty_span(old,next,false));}
 }}}
 start.elapsed().as_nanos()
}
fn model(history:&[u8;30])->super::render::Model<'_>{
 super::render::Model{wpm:0,layer:0,mods:0,leds:0,battery:Some(82),usb:false,mode:0,link:2,page:0,selection:0,brightness:20,history}
}
fn trace_report(){
 use super::render::Frame;
 let zero=[0;30];let mut traces=Vec::new();
 let idle=model(&zero);let frames:Vec<_>=(0..121).map(|step|Frame::draw(true,&idle,3000+step*50).hardware()).collect();traces.push(trace("static_left_6s",&frames));
 let mut history=History::new();let mut smooth=SmoothWpm::new();let mut frames=Vec::new();
 for step in 0..161{
  let tick=3000+step*50;let target=[0,35,80,45,105,20,60,0][(step/20).min(7)as usize];history.update(tick,target);let shown=smooth.update(target,tick);let live=history.live(shown);let mut m=model(&live);m.wpm=shown;frames.push(Frame::draw(false,&m,tick).hardware());
 }
 traces.push(trace("right_wpm_8s",&frames));
 let mut frames=Vec::new();
 for step in 0..121{
  let mut m=model(&zero);m.wpm=30;m.page=if step<48{1}else if step<90{2}else{3};m.selection=if m.page==1{(step/6%8)as u8}else{(step/6%7)as u8};m.brightness=BRIGHT_LEVELS[(step/3%10)as usize];frames.push(Frame::draw(true,&m,3000+step*50).hardware());
 }
 traces.push(trace("left_menu_6s",&frames));
 for left in [true,false]{let mut m=model(&zero);m.link=1;let frames:Vec<_>=(0..121).map(|step|Frame::draw(left,&m,3000+step*50).hardware()).collect();traces.push(trace(if left{"left_link_blink_6s"}else{"right_link_blink_6s"},&frames));}
 let alternating=core::array::from_fn(|i|if i%2==0{0xa5}else{0});traces.push(trace("worst_alternating_columns",&[[0;512],alternating]));
 let sparse=core::array::from_fn(|i|if i%8==0{0xa5}else{0});traces.push(trace("max_candidate_sparse_columns",&[[0;512],sparse]));
 let report=format!(r#"{{"schema":"pandakb-oled-transfer-v1","measurement":"host-rendered deterministic traces; byte-cost model, not hardware timing or power","host_profile":"{}","host_timing_comparison":"changed-frame planning with unchanged-frame guard; host nanoseconds are not nRF CPU or I2C timing","dp_candidates_per_page_bound":136,"warm_first_frame_excluded":true,"initialization_command_excluded":true,"data_chunk_bytes":16,"page_command_bytes":6,"control_bytes_per_write":1,"address_bytes_per_transaction":1,"traces":[{}]}}"#,if cfg!(debug_assertions){"debug"}else{"release"},traces.join(","));
 if let Ok(path)=std::env::var("PANDA_OLED_TRACE_REPORT"){let path=std::path::Path::new(&path);if let Some(parent)=path.parent(){std::fs::create_dir_all(parent).unwrap();}std::fs::write(path,&report).unwrap();}
 println!("OLED_TRACE_REPORT {report}");
}
const BRIGHT_LEVELS:[u8;10]=[0,11,22,33,44,56,67,78,89,100];

pub fn verify(){
 let mut smooth=SmoothWpm::new();assert_eq!(smooth.update(100,1000),0);
 let values:[u16;5]=core::array::from_fn(|i|smooth.value(1000+i as u64*50));assert_eq!(values,[0,25,50,75,100]);
 assert_eq!(smooth.update(20,1200),100);assert_eq!(smooth.value(1300),60);assert_eq!(smooth.value(1400),20);
 smooth.update(120,1400);let before=smooth.value(1450);assert_eq!(smooth.update(40,1450),before,"New BLE sample must not jump the displayed value");assert_eq!(smooth.value(1650),40);
 let mut history=History::new();history.update(0,0);history.update(100,40);assert!(history.samples.iter().all(|n|*n==0));assert_eq!(history.live(40)[29],40,"Live endpoint must update before the two-second bucket");
 history.update(2000,20);assert_eq!(history.samples[29],20);history.update(8000,50);assert_eq!(history.samples[26],20);assert_eq!(&history.samples[27..],&[0,0,50],"Missed buckets must not invent a plateau");history.update(100000,7);assert!(history.samples[..29].iter().all(|n|*n==0));assert_eq!(history.samples[29],7);
 let old=[0u8;128];assert_eq!(dirty_span(&old,&old,false),None);assert_eq!(dirty_span(&old,&old,true),Some((0,128)));
 for index in 0..128{let mut next=old;next[index]=255;assert_eq!(dirty_span(&old,&next,false),Some((index,index+1)));}
 for changed in 0..512{
  let mut physical=[0u8;512];let mut next=physical;next[changed]=0xa5;
  let mut transferred=0;for page in 0..4{let base=page*128;if let Some((start,end))=dirty_span(&physical[base..base+128],&next[base..base+128],false){transferred+=end-start;physical[base+start..base+end].copy_from_slice(&next[base+start..base+end]);}}
  assert_eq!(physical,next);assert_eq!(transferred,1,"One-byte change must not resend a 512-byte frame");
 }
 verify_spans();trace_report();
 println!("PASS display: 50 ms local WPM animation, continuous retargeting, immediate graph endpoint, 60-second history and missed buckets, all 512 dirty-byte transfers and forced full refresh");
}
