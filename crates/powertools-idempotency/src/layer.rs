use std::future::Future;
use std::pin::Pin;
use std::task::{Context as TaskContext, Poll};

use lambda_runtime::{Error, LambdaEvent};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tower_layer::Layer;
use tower_service::Service;

use crate::error::RunError;
use crate::idempotency::Idempotency;
use crate::store::PersistenceStore;

/// Makes a whole Lambda handler idempotent, like Powertools' `@idempotent` decorator.
///
/// The event payload is the key source (narrowed by `event_key_jmespath`), and the
/// invocation's deadline bounds the `INPROGRESS` lock. Put it inside `PowertoolsLayer`.
///
/// ```no_run
/// use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
/// use powertools_idempotency::{Idempotency, IdempotencyConfig, IdempotencyLayer, MemoryStore};
/// use serde_json::{Value, json};
///
/// async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
///     Ok(json!({"charged": event.payload["order_id"]}))
/// }
///
/// # async fn run() -> Result<(), Error> {
/// let idempotency = Idempotency::new(MemoryStore::new())
///     .with_config(IdempotencyConfig::new().with_event_key_jmespath("order_id")?);
/// let service = ServiceBuilder::new()
///     .layer(IdempotencyLayer::new(idempotency))
///     .service_fn(handler);
/// lambda_runtime::run(service).await
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct IdempotencyLayer<S> {
    idempotency: Idempotency<S>,
}

impl<S> IdempotencyLayer<S> {
    /// Wraps handlers with `idempotency`.
    #[must_use]
    pub fn new(idempotency: Idempotency<S>) -> Self {
        Self { idempotency }
    }
}

impl<St, Inner> Layer<Inner> for IdempotencyLayer<St> {
    type Service = IdempotencyService<St, Inner>;

    fn layer(&self, inner: Inner) -> Self::Service {
        IdempotencyService {
            idempotency: self.idempotency.clone(),
            inner,
        }
    }
}

/// The service produced by [`IdempotencyLayer`].
#[derive(Debug, Clone)]
pub struct IdempotencyService<St, Inner> {
    idempotency: Idempotency<St>,
    inner: Inner,
}

impl<St, Inner, T> Service<LambdaEvent<T>> for IdempotencyService<St, Inner>
where
    St: PersistenceStore,
    Inner: Service<LambdaEvent<T>> + Clone + Send + 'static,
    Inner::Future: Send + 'static,
    Inner::Response: Serialize + DeserializeOwned + Send + 'static,
    Inner::Error: Into<Error> + Send,
    T: Serialize + Send + 'static,
{
    type Response = Inner::Response;
    type Error = Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut TaskContext<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, event: LambdaEvent<T>) -> Self::Future {
        // The clone takes over the readiness that poll_ready reserved on `self.inner`.
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);
        let idempotency = self.idempotency.clone();
        Box::pin(async move {
            let payload = serde_json::to_value(&event.payload)?;
            let deadline = Some(event.context.deadline).filter(|d| *d > 0);
            idempotency
                .run(&payload, deadline, move || inner.call(event))
                .await
                .map_err(|error| match error {
                    RunError::Handler(error) => error.into(),
                    RunError::Idempotency(error) => Error::from(error),
                })
        })
    }
}
