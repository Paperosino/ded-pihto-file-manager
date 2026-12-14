//! Observe the status before object_store erases the transport error type.
//! Keep its standard connector, retry policy and response stream intact.
use object_store::{
    ClientOptions,
    client::{
        HttpClient, HttpConnector, HttpError, HttpRequest, HttpResponse, HttpService,
        ReqwestConnector,
    },
};

#[derive(Debug)]
pub(super) struct Connector;
impl HttpConnector for Connector {
    fn connect(&self, options: &ClientOptions) -> object_store::Result<HttpClient> {
        Ok(HttpClient::new(Observed(ReqwestConnector::default().connect(options)?)))
    }
}
#[derive(Debug)]
struct Observed(HttpClient);

#[async_trait::async_trait]
impl HttpService for Observed {
    async fn call(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        crate::protocol::clear();
        let response = self.0.execute(request).await?;
        let status = response.status();
        if !status.is_success() {
            let code = match status.as_u16() {
                401 | 403 => "signIn",
                404 => "missingFolder",
                412 => "changed",
                _ => "connection",
            };
            crate::protocol::status("S3", u32::from(status.as_u16()), code);
        }
        Ok(response)
    }
}
