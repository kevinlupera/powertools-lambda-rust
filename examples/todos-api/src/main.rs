//! Example REST API with the Powertools event handler. The same binary works behind an API
//! Gateway REST or HTTP API, an Application Load Balancer or a Lambda Function URL.
//!
//! Run it locally with `scripts/run-example.sh todos-api`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use lambda_runtime::{Error, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::event_handler::{
    CorsConfig, Json, RouteRequest, Router, ServiceError, StatusCode,
};
use powertools_lambda::logger::Logger;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
struct Todo {
    id: u32,
    title: String,
    done: bool,
}

#[derive(Debug, Deserialize)]
struct NewTodo {
    title: String,
}

/// Lives as long as the execution environment; a real API would use DynamoDB.
type Store = Arc<Mutex<BTreeMap<u32, Todo>>>;

fn todo_id(request: &RouteRequest) -> Result<u32, ServiceError> {
    request
        .path_param("todo_id")
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| ServiceError::bad_request("todo_id must be a number"))
}

fn app(store: &Store) -> Router {
    let list = Arc::clone(store);
    let get = Arc::clone(store);
    let create = Arc::clone(store);
    Router::new()
        .get("/todos", move |_request: RouteRequest| {
            let todos: Vec<Todo> = list
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .values()
                .cloned()
                .collect();
            async move {
                tracing::info!(count = todos.len(), "listing todos");
                Ok::<_, Error>(Json(todos))
            }
        })
        .get("/todos/<todo_id>", move |request: RouteRequest| {
            let found = todo_id(&request).map(|id| {
                (
                    id,
                    get.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&id)
                        .cloned(),
                )
            });
            async move {
                let (id, todo) = found?;
                tracing::info!(todo_id = id, found = todo.is_some(), "fetching todo");
                todo.map(Json)
                    .ok_or_else(|| ServiceError::not_found(format!("todo {id} not found")))
            }
        })
        .post("/todos", move |request: RouteRequest| {
            let created = request.json::<NewTodo>().map(|new| {
                let mut todos = create.lock().unwrap_or_else(PoisonError::into_inner);
                let id = todos.keys().next_back().map_or(1, |last| last + 1);
                let todo = Todo {
                    id,
                    title: new.title,
                    done: false,
                };
                todos.insert(id, todo.clone());
                todo
            });
            async move {
                let todo = created?;
                tracing::info!(todo_id = todo.id, "todo created");
                Ok::<_, Error>((StatusCode::CREATED, Json(todo)))
            }
        })
        .with_cors(CorsConfig::new())
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let store = Store::default();
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service(app(&store).into_lambda_service());
    lambda_runtime::run(service).await
}
