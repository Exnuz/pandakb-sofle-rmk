//! Correlate self-identifying Vial replies; never decode unlock bytes as a matrix.
pub fn matches(req:&[u8;32],reply:&[u8;32])->bool{
 // Unsupported commands echo their request with only the command changed.
 // Accept that explicit failure without weakening matrix/unlock separation.
 if reply[0] == 255 && reply[1..] == req[1..] { return true; }
 match (req[0],req[1]){
  (2,3)=>reply[0]==2&&reply[1]==3,
  (0xfe,5)=>reply[0]<=1&&reply[1]<=1&&reply[2..6]==[0,0,4,4]&&reply[6..].iter().all(|v|*v==255),
  (1,_)=>reply[0]==1,
  (0x11,_)=>reply[0]==0x11,
  (7|8,_)=>reply[0]==req[0]&&reply[1]==req[1],
  (2,0xa7|0xa9|0xab)=>reply[..5]==req[..5],
  (2,0xa4|0xa5|0xa6|0xa8|0xaa|0xaf|0xb0|0xb2|0xb4|0xb5|0xb7|0xbb|0xbc..=0xbf)=>reply==req,
  (2,0xba)=>reply[..3]==req[..3],
  (2,0xae)=>reply[..3]==req[..3],
  (2,0xac|0xad|0xb1|0xb3|0xb6|0xb8|0xb9)=>reply[0]==2&&reply[1]==req[1],
  _=>true
 }
}
