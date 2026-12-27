//! Optional, in-memory only. A single worker batches related events.
//! Unknown delivery is not retried because the endpoint does not deduplicate.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, SyncSender},
    OnceLock,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
enum Message {
    Name(&'static str, u64),
    Flush(mpsc::Sender<()>),
}
static CH: OnceLock<SyncSender<Message>> = OnceLock::new();
static OFF: AtomicBool = AtomicBool::new(false);
pub fn disable(off: bool) {
    OFF.store(off, Ordering::Release);
}
pub fn send(name: &'static str) {
    if OFF.load(Ordering::Acquire) {
        return;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let tx=CH.get_or_init(||{
  let (tx,rx)=mpsc::sync_channel(128);
  let sid=format!("desktop-{}",now.as_nanos());
  let _=std::thread::Builder::new().name("usage".into()).spawn(move||{
    while let Ok(mut item)=rx.recv(){
     let mut batch=vec![];
     let mut ack=None;
     loop{
        match item{
         Message::Name(n,t)=>batch.push(serde_json::json!({"type":"event","name":n,"path":"/desktop/","t":t,"props":{"version":env!("CARGO_PKG_VERSION")}})),
         Message::Flush(done)=>{ack=Some(done);break;}
        }
        if batch.len()>=12{break}
        match rx.recv_timeout(Duration::from_millis(120)){Ok(x)=>item=x,Err(_)=>break}
     }
     if !batch.is_empty()&&!OFF.load(Ordering::Acquire){
        let body=serde_json::json!({"sid":sid,"events":batch}).to_string();
        if !matches!(crate::platform::win::https_post_json(&format!("{}/analytics/collect",crate::license::API_BASE),&body),Ok((200..=299,_))){
            crate::log_line("Optional usage batch not confirmed.");
        }
     }
     if let Some(done)=ack{let _=done.send(());}
    }
  });
  tx
 });
    if tx.try_send(Message::Name(name, now.as_millis() as u64)).is_err() {
        crate::log_line("Optional usage queue unavailable.");
    }
}
pub fn flush() {
    if let Some(tx) = CH.get() {
        let (done, rx) = mpsc::channel();
        if tx.try_send(Message::Flush(done)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_millis(1500));
        }
    }
}
