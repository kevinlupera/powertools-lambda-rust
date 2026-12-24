//! The AWS sources, each behind its own feature.

#[cfg(any(
    feature = "ssm",
    feature = "secrets",
    feature = "appconfig",
    feature = "dynamodb"
))]
pub(crate) async fn sdk_config() -> aws_config::SdkConfig {
    aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await
}

#[cfg(any(
    feature = "ssm",
    feature = "secrets",
    feature = "appconfig",
    feature = "dynamodb"
))]
pub(crate) fn source_error<E: std::error::Error + Send + Sync + 'static>(
    error: E,
) -> crate::ParametersError {
    crate::ParametersError::Source(Box::new(error))
}

#[cfg(feature = "ssm")]
mod ssm {
    use std::collections::HashMap;

    use aws_sdk_ssm::Client;
    use aws_sdk_ssm::operation::get_parameter::GetParameterError;

    use super::{sdk_config, source_error};
    use crate::{FetchOptions, ParameterStore, ParametersError};

    /// SSM Parameter Store, like Powertools' `SSMProvider`.
    #[derive(Debug, Clone)]
    pub struct SsmStore {
        client: Client,
    }

    impl SsmStore {
        /// Uses an existing client.
        #[must_use]
        pub fn new(client: Client) -> Self {
            Self { client }
        }

        /// Loads the AWS configuration from the environment.
        pub async fn from_env() -> Self {
            Self::new(Client::new(&sdk_config().await))
        }
    }

    impl ParameterStore for SsmStore {
        async fn fetch(
            &self,
            name: &str,
            options: FetchOptions,
        ) -> Result<String, ParametersError> {
            let output = self
                .client
                .get_parameter()
                .name(name)
                .with_decryption(options.decrypt)
                .send()
                .await
                .map_err(|error| match error.as_service_error() {
                    Some(GetParameterError::ParameterNotFound(_)) => ParametersError::NotFound {
                        name: name.to_string(),
                    },
                    _ => source_error(error),
                })?;
            output
                .parameter()
                .and_then(|p| p.value())
                .map(str::to_string)
                .ok_or_else(|| ParametersError::NotFound {
                    name: name.to_string(),
                })
        }

        async fn fetch_multiple(
            &self,
            path: &str,
            options: FetchOptions,
        ) -> Result<HashMap<String, String>, ParametersError> {
            let prefix = format!("{}/", path.trim_end_matches('/'));
            let mut values = HashMap::new();
            let mut pages = self
                .client
                .get_parameters_by_path()
                .path(path)
                .recursive(options.recursive)
                .with_decryption(options.decrypt)
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                let page = page.map_err(source_error)?;
                for parameter in page.parameters() {
                    if let (Some(name), Some(value)) = (parameter.name(), parameter.value()) {
                        let key = name.strip_prefix(&prefix).unwrap_or(name);
                        values.insert(key.trim_start_matches('/').to_string(), value.to_string());
                    }
                }
            }
            Ok(values)
        }
    }
}

#[cfg(feature = "ssm")]
pub use ssm::SsmStore;

#[cfg(feature = "secrets")]
mod secrets {
    use aws_sdk_secretsmanager::Client;
    use aws_sdk_secretsmanager::operation::get_secret_value::GetSecretValueError;

    use super::{sdk_config, source_error};
    use crate::{FetchOptions, ParameterStore, ParametersError};

    /// Secrets Manager, like Powertools' `SecretsProvider`. Values are the secret strings.
    #[derive(Debug, Clone)]
    pub struct SecretsStore {
        client: Client,
    }

    impl SecretsStore {
        /// Uses an existing client.
        #[must_use]
        pub fn new(client: Client) -> Self {
            Self { client }
        }

        /// Loads the AWS configuration from the environment.
        pub async fn from_env() -> Self {
            Self::new(Client::new(&sdk_config().await))
        }
    }

    impl ParameterStore for SecretsStore {
        async fn fetch(
            &self,
            name: &str,
            _options: FetchOptions,
        ) -> Result<String, ParametersError> {
            let output = self
                .client
                .get_secret_value()
                .secret_id(name)
                .send()
                .await
                .map_err(|error| match error.as_service_error() {
                    Some(GetSecretValueError::ResourceNotFoundException(_)) => {
                        ParametersError::NotFound {
                            name: name.to_string(),
                        }
                    }
                    _ => source_error(error),
                })?;
            if let Some(text) = output.secret_string() {
                return Ok(text.to_string());
            }
            output
                .secret_binary()
                .map(|blob| String::from_utf8_lossy(blob.as_ref()).into_owned())
                .ok_or_else(|| ParametersError::NotFound {
                    name: name.to_string(),
                })
        }
    }
}

#[cfg(feature = "secrets")]
pub use secrets::SecretsStore;

#[cfg(feature = "appconfig")]
mod appconfig {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, PoisonError};

    use aws_sdk_appconfigdata::Client;

    use super::{sdk_config, source_error};
    use crate::{FetchOptions, ParameterStore, ParametersError};

    /// AppConfig, through the AppConfig Data API, like Powertools' `AppConfigProvider`. The
    /// name passed to `get` is the configuration profile.
    ///
    /// It keeps one configuration session per profile and the last configuration it received,
    /// because AppConfig only sends the configuration again when it changes.
    #[derive(Debug, Clone)]
    pub struct AppConfigStore {
        client: Client,
        application: String,
        environment: String,
        sessions: Arc<Mutex<HashMap<String, (String, String)>>>,
    }

    impl AppConfigStore {
        /// Uses an existing client for `application` and `environment` (names or ids).
        #[must_use]
        pub fn new(
            client: Client,
            application: impl Into<String>,
            environment: impl Into<String>,
        ) -> Self {
            Self {
                client,
                application: application.into(),
                environment: environment.into(),
                sessions: Arc::default(),
            }
        }

        /// Loads the AWS configuration from the environment. The application defaults to
        /// `POWERTOOLS_SERVICE_NAME`, like Powertools.
        pub async fn from_env(environment: impl Into<String>) -> Self {
            let application = std::env::var("POWERTOOLS_SERVICE_NAME").unwrap_or_default();
            Self::new(Client::new(&sdk_config().await), application, environment)
        }

        /// Uses `application` instead of `POWERTOOLS_SERVICE_NAME`.
        #[must_use]
        pub fn with_application(mut self, application: impl Into<String>) -> Self {
            self.application = application.into();
            self
        }
    }

    impl ParameterStore for AppConfigStore {
        async fn fetch(
            &self,
            name: &str,
            _options: FetchOptions,
        ) -> Result<String, ParametersError> {
            let session = self
                .sessions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(name)
                .cloned();
            let (token, last) = if let Some(session) = session {
                session
            } else {
                let started = self
                    .client
                    .start_configuration_session()
                    .application_identifier(&self.application)
                    .environment_identifier(&self.environment)
                    .configuration_profile_identifier(name)
                    .send()
                    .await
                    .map_err(source_error)?;
                let token = started
                    .initial_configuration_token()
                    .ok_or_else(|| ParametersError::NotFound {
                        name: name.to_string(),
                    })?
                    .to_string();
                (token, String::new())
            };
            let output = self
                .client
                .get_latest_configuration()
                .configuration_token(token)
                .send()
                .await
                .map_err(source_error)?;
            let received = output
                .configuration()
                .map(|blob| String::from_utf8_lossy(blob.as_ref()).into_owned())
                .filter(|text| !text.is_empty());
            let value = received.unwrap_or(last);
            if let Some(next) = output.next_poll_configuration_token() {
                self.sessions
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(name.to_string(), (next.to_string(), value.clone()));
            }
            Ok(value)
        }
    }
}

#[cfg(feature = "appconfig")]
pub use appconfig::AppConfigStore;

#[cfg(feature = "dynamodb")]
mod dynamodb {
    use std::collections::HashMap;

    use aws_sdk_dynamodb::Client;
    use aws_sdk_dynamodb::types::AttributeValue;

    use super::{sdk_config, source_error};
    use crate::{FetchOptions, ParameterStore, ParametersError};

    /// A DynamoDB table of parameters, like Powertools' `DynamoDBProvider`: `get` reads the item
    /// whose `id` is the name; `get_multiple` reads every item whose `id` is the path, keyed by
    /// its `sk`. Values come from the `value` attribute.
    #[derive(Debug, Clone)]
    pub struct DynamoDbStore {
        client: Client,
        table: String,
        key_attr: String,
        sort_attr: String,
        value_attr: String,
    }

    impl DynamoDbStore {
        /// Uses an existing client and `table`, with Powertools' attribute names.
        #[must_use]
        pub fn new(client: Client, table: impl Into<String>) -> Self {
            Self {
                client,
                table: table.into(),
                key_attr: "id".into(),
                sort_attr: "sk".into(),
                value_attr: "value".into(),
            }
        }

        /// Loads the AWS configuration from the environment.
        pub async fn from_env(table: impl Into<String>) -> Self {
            Self::new(Client::new(&sdk_config().await), table)
        }

        /// Overrides the attribute names (`id`, `sk`, `value` by default).
        #[must_use]
        pub fn with_attributes(
            mut self,
            key_attr: impl Into<String>,
            sort_attr: impl Into<String>,
            value_attr: impl Into<String>,
        ) -> Self {
            self.key_attr = key_attr.into();
            self.sort_attr = sort_attr.into();
            self.value_attr = value_attr.into();
            self
        }
    }

    impl ParameterStore for DynamoDbStore {
        async fn fetch(
            &self,
            name: &str,
            _options: FetchOptions,
        ) -> Result<String, ParametersError> {
            let output = self
                .client
                .get_item()
                .table_name(&self.table)
                .key(&self.key_attr, AttributeValue::S(name.to_string()))
                .send()
                .await
                .map_err(source_error)?;
            output
                .item()
                .and_then(|item| item.get(&self.value_attr))
                .and_then(|v| v.as_s().ok())
                .cloned()
                .ok_or_else(|| ParametersError::NotFound {
                    name: name.to_string(),
                })
        }

        async fn fetch_multiple(
            &self,
            path: &str,
            _options: FetchOptions,
        ) -> Result<HashMap<String, String>, ParametersError> {
            let mut values = HashMap::new();
            let mut pages = self
                .client
                .query()
                .table_name(&self.table)
                .key_condition_expression("#id = :id")
                .expression_attribute_names("#id", &self.key_attr)
                .expression_attribute_values(":id", AttributeValue::S(path.to_string()))
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                let page = page.map_err(source_error)?;
                for item in page.items() {
                    let key = item.get(&self.sort_attr).and_then(|v| v.as_s().ok());
                    let value = item.get(&self.value_attr).and_then(|v| v.as_s().ok());
                    if let (Some(key), Some(value)) = (key, value) {
                        values.insert(key.clone(), value.clone());
                    }
                }
            }
            Ok(values)
        }
    }
}

#[cfg(feature = "dynamodb")]
pub use dynamodb::DynamoDbStore;
