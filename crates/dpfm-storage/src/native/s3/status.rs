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
#[derive(Debug)]
struct Observed(HttpClient);
impl HttpConnector for Connector {
    fn connect(&self, options: &ClientOptions) -> object_store::Result<HttpClient> {
        Ok(HttpClient::new(Observed(ReqwestConnector::default().connect(options)?)))
    }
}

#[async_trait::async_trait]
impl HttpService for Observed {
    async fn call(&self, mut request: HttpRequest) -> Result<HttpResponse, HttpError> {
        // The public MultipartStore API otherwise completes in overwrite mode.
        // This client never publishes an object over an existing key.
        if request.method() == reqwest::Method::POST
            && request
                .uri()
                .query()
                .is_some_and(|query| query.split('&').any(|field| field.starts_with("uploadId=")))
        {
            request.headers_mut().insert(
                reqwest::header::IF_NONE_MATCH,
                reqwest::header::HeaderValue::from_static("*"),
            );
        }
        crate::protocol::clear();
        let response = self.0.execute(request).await?;
        let status = response.status();
        if !status.is_success() {
            let code = match status.as_u16() {
                401 | 403 => crate::StorageError::SignIn,
                404 => crate::StorageError::MissingFolder,
                412 => crate::StorageError::Changed,
                _ => crate::StorageError::Connection,
            };
            crate::protocol::status("S3", u32::from(status.as_u16()), code);
        }
        Ok(response)
    }
}
