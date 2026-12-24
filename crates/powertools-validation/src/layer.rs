use std::future::Future;
use std::pin::Pin;
use std::task::{Context as TaskContext, Poll};

use lambda_runtime::{Error, LambdaEvent};
use serde::Serialize;
use tower_layer::Layer;
use tower_service::Service;

use crate::error::ValidationError;
use crate::schema::Validator;

/// Checks each event before the handler runs, and optionally the handler's response, like
/// Powertools' `@validator(inbound_schema=..., outbound_schema=..., envelope=...)`.
///
/// An event that fails never reaches the handler: the invocation fails with the
/// [`SchemaValidationError`](crate::SchemaValidationError) message. A response that fails is
/// not returned.
///
/// ```no_run
/// use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
/// use powertools_validation::{Schema, ValidationLayer, Validator, envelopes};
/// use serde_json::{Value, json};
///
/// # async fn run() -> Result<(), Error> {
/// let inbound = Validator::new(Schema::new(&json!({"type": "object", "required": ["id"]}))?)
///     .with_envelope(envelopes::EVENTBRIDGE)?;
/// let service = ServiceBuilder::new()
///     .layer(ValidationLayer::new().inbound(inbound))
///     .service_fn(|event: LambdaEvent<Value>| async move { Ok::<_, Error>(event.payload) });
/// lambda_runtime::run(service).await
/// # }
/// ```
#[derive(Debug, Clone, Default)]
pub struct ValidationLayer {
    inbound: Option<Validator>,
    outbound: Option<Validator>,
}

impl ValidationLayer {
    /// Checks nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks each event.
    #[must_use]
    pub fn inbound(mut self, validator: Validator) -> Self {
        self.inbound = Some(validator);
        self
    }

    /// Checks each response.
    #[must_use]
    pub fn outbound(mut self, validator: Validator) -> Self {
        self.outbound = Some(validator);
        self
    }
}

impl<S> Layer<S> for ValidationLayer {
    type Service = ValidationService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        ValidationService {
            layer: self.clone(),
            inner,
        }
    }
}

/// The service produced by [`ValidationLayer`].
#[derive(Debug, Clone)]
pub struct ValidationService<S> {
    layer: ValidationLayer,
    inner: S,
}

fn check<T: Serialize>(validator: Option<&Validator>, value: &T) -> Result<(), ValidationError> {
    let Some(validator) = validator else {
        return Ok(());
    };
    let json = serde_json::to_value(value)
        .map_err(|error| ValidationError::Serialization(error.to_string()))?;
    validator.validate(&json).map(|_| ())
}

impl<S, T> Service<LambdaEvent<T>> for ValidationService<S>
where
    S: Service<LambdaEvent<T>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Response: Serialize + Send + 'static,
    S::Error: Into<Error>,
    T: Serialize + Send + 'static,
{
    type Response = S::Response;
    type Error = Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut TaskContext<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, event: LambdaEvent<T>) -> Self::Future {
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);
        let layer = self.layer.clone();
        Box::pin(async move {
            check(layer.inbound.as_ref(), &event.payload)?;
            let response = inner.call(event).await.map_err(Into::into)?;
            check(layer.outbound.as_ref(), &response)?;
            Ok(response)
        })
    }
}
