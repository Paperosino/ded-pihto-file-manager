//! Cancelable device and GVfs requests. No addresses or backend diagnostics enter logs.
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, busy)]
        #[qproperty(QString, devices)]
        #[qproperty(QString, failure)]
        #[qproperty(QString, holders)]
        #[qproperty(QString, remote)]
        #[qproperty(QString, preview)]
        type StorageModel = super::StorageModelRust;
        #[qinvokable]
        fn request(self: Pin<&mut StorageModel>, action: QString, input: QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut StorageModel>);
        #[qinvokable]
        fn login(self: Pin<&mut StorageModel>, address: QString, user: QString, secret: QString);
        #[qinvokable]
        fn visit(self: Pin<&mut StorageModel>, index: i32);
        #[qinvokable]
        fn leave(self: Pin<&mut StorageModel>);
        #[qsignal]
        fn mounted(self: Pin<&mut StorageModel>, uri: QString);
    }
    impl cxx_qt::Threading for StorageModel {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::{pin::Pin, time::Duration};
use tokio_util::sync::CancellationToken;
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
#[derive(Default)]
pub struct StorageModelRust {
    busy: bool,
    devices: QString,
    failure: QString,
    holders: QString,
    remote: QString,
    preview: QString,
    browser: Option<hics_fm_storage::native::Browser>,
    token: CancellationToken,
}
impl Drop for StorageModelRust {
    fn drop(&mut self) {
        self.token.cancel();
    }
}
impl qobject::StorageModel {
    fn cancel(mut self: Pin<&mut Self>) {
        self.rust().token.cancel();
        self.as_mut().set_holders(QString::default());
        self.as_mut().set_failure(QString::default());
        self.set_busy(false);
    }
    fn leave(mut self: Pin<&mut Self>) {
        self.as_mut().cancel();
        self.as_mut().rust_mut().browser = None;
        self.as_mut().set_preview(QString::default());
        self.set_remote(QString::default());
    }
    fn login(self: Pin<&mut Self>, address: QString, user: QString, secret: QString) {
        if self.rust().busy {
            return;
        }
        let args =
            (address.to_string(), user.to_string(), zeroize::Zeroizing::new(secret.to_string()));
        self.remote_task(Some(args), -1)
    }
    fn visit(mut self: Pin<&mut Self>, index: i32) {
        if self.rust().busy {
            return;
        }
        if index == -1 && !self.rust().preview.to_string().is_empty() {
            self.set_preview(QString::default());
            return;
        }
        self.as_mut().remote_task(None, index)
    }
    fn remote_task(
        mut self: Pin<&mut Self>,
        login: Option<(String, String, zeroize::Zeroizing<String>)>,
        index: i32,
    ) {
        let Some(runtime) = crate::RUNTIME.get() else { return };
        let mut browser = self.as_mut().rust_mut().browser.take();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().token = token.clone();
        self.as_mut().set_failure(QString::default());
        let qt = self.qt_thread();
        self.set_busy(true);
        runtime.spawn(async move {
            let future=async {
                let _permit=SLOTS.acquire().await.map_err(|_|"unavailable")?;
                if let Some((url,user,pass))=login {
                    let (session,listing)=hics_fm_storage::native::Browser::connect(&url,user,pass).await?;
                    browser=Some(session);
                    Ok(listing)
                }else{
                    browser.as_mut().ok_or("changed")?.select(index).await
                }
            };
            let result=tokio::select!{
                _=token.cancelled()=>return,
                result=tokio::time::timeout(Duration::from_secs(30),future)=>result.unwrap_or(Err("timeout")),
            };
            let _=qt.queue(move |mut model|{
                if token.is_cancelled(){return;}
                model.as_mut().rust_mut().browser=browser;
                match result{
                    Ok(value) if value.get("preview").is_some()=>model.as_mut().set_preview(QString::from(&value.to_string())),
                    Ok(value)=>model.as_mut().set_remote(QString::from(&value.to_string())),
                    Err(code)=>model.as_mut().set_failure(QString::from(code)),
                }
                model.set_busy(false);
            });
        });
    }
    fn request(mut self: Pin<&mut Self>, action: QString, input: QString) {
        if self.rust().busy {
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else { return };
        let action = action.to_string();
        let input = input.to_string();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().token = token.clone();
        self.as_mut().set_holders(QString::default());
        self.as_mut().set_failure(QString::default());
        if action == "list" {
            self.as_mut().set_devices(QString::default());
        }
        let qt = self.qt_thread();
        self.set_busy(true);
        runtime.spawn(async move{
            let cancel=hics_fm_storage::Cancellable::new();
            let work=cancel.clone();
            let result=tokio::select!{
                _=token.cancelled()=>{hics_fm_storage::cancel(&cancel);return;},
                _=tokio::time::sleep(Duration::from_secs(30))=>{hics_fm_storage::cancel(&cancel);Err("timeout")},
                result=async move{
                    let permit=SLOTS.acquire().await.map_err(|_|"unavailable")?;
                    tokio::task::spawn_blocking(move || {
                        let _permit=permit;
                        hics_fm_storage::execute(&action,&input,&work)
                    }).await.map_err(|_|"unavailable")?
                }=>result,
            };
            let _=qt.queue(move |mut model|{
                if token.is_cancelled(){return;}
                match result{
                    Ok(value)=>{
                        if let Some(pids)=value["holders"].as_array(){
                            let list=pids.iter().filter_map(serde_json::Value::as_u64)
                                .map(|pid|pid.to_string()).collect::<Vec<_>>().join(", ");
                            model.as_mut().set_holders(QString::from(&list));
                        }
                        if let Some(code)=value["failure"].as_str(){
                            model.as_mut().set_failure(QString::from(code));
                        }
                        if let Some(rows)=value.get("rows"){model.as_mut().set_devices(QString::from(&rows.to_string()));}
                        model.as_mut().set_busy(false);
                        if let Some(uri)=value["open"].as_str(){model.mounted(QString::from(uri));}
                    },
                    Err(code)=>{
                        model.as_mut().set_failure(QString::from(code));
                        model.set_busy(false);
                    }
                }
            });
        });
    }
}
