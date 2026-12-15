//! Server functions: one `async fn` that runs on the server and is called
//! over HTTP from the browser.
//!
//! [`server_fn!`](crate::server_fn) keeps the body on native builds. On
//! `wasm32` it replaces the body with a `POST` to [`ServerFnRoute::path`]. The
//! arguments travel as a JSON object, the result as `{"ok":..}` or
//! `{"err":..}`; all types implement [`Transfer`].
//!
//! On the server, collect the routes in [`ServerFns`] and pass matching
//! requests to [`ServerFns::call`]. Any HTTP stack works.
//!
//! ```rust
//! use lumivy::server::{ServerFnError, ServerFns};
//! use lumivy::server_fn;
//!
//! server_fn! {
//!     pub async fn add(a: i32, b: i32) -> Result<i32, ServerFnError> {
//!         a.checked_add(b).ok_or_else(|| ServerFnError::new("overflow"))
//!     }
//! }
//!
//! fn main() {
//!     let fns = ServerFns::new().with(add::route());
//!     assert!(add::PATH.starts_with("/_lumivy/fn/") && add::PATH.ends_with("::add"));
//!     let call = fns.call(add::PATH, r#"{"a":2,"b":40}"#.into()).unwrap();
//!     assert_eq!(lumivy::task::block_on(call), r#"{"ok":42}"#);
//! }
//! ```

use crate::Transfer;
use lumivy_core::transfer::{write_json_str, JsonReader};
use std::fmt;
use std::future::Future;
use std::pin::Pin;

/// URL prefix of every server function route.
pub const SERVER_FN_PREFIX: &str = "/_lumivy/fn/";

/// Error returned by a server function, or by the call that reached it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFnError {
    pub message: String,
}

impl ServerFnError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ServerFnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ServerFnError {}

impl From<String> for ServerFnError {
    fn from(message: String) -> Self {
        Self { message }
    }
}

impl From<&str> for ServerFnError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

impl Transfer for ServerFnError {
    fn write_json(&self, out: &mut String) {
        write_json_str(out, &self.message);
    }
    fn read_json(r: &mut JsonReader<'_>) -> Option<Self> {
        r.string().map(Self::from)
    }
}

/// Future returned by a server function handler: the JSON reply.
pub type ServerFnFuture = Pin<Box<dyn Future<Output = String> + Send + 'static>>;

/// One registered server function.
#[derive(Clone, Copy, Debug)]
pub struct ServerFnRoute {
    pub path: &'static str,
    pub handler: fn(String) -> ServerFnFuture,
}

/// The server functions an app serves.
#[derive(Clone, Debug, Default)]
pub struct ServerFns {
    routes: Vec<ServerFnRoute>,
}

impl ServerFns {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a route, usually `my_fn::route()`.
    pub fn with(mut self, route: ServerFnRoute) -> Self {
        self.register(route);
        self
    }

    pub fn register(&mut self, route: ServerFnRoute) {
        self.routes.retain(|r| r.path != route.path);
        self.routes.push(route);
    }

    /// Registered paths.
    pub fn paths(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.routes.iter().map(|r| r.path)
    }

    /// Run the function behind `path` with the JSON request `body`.
    /// `None` when no function has this path. Reply with status 200 and
    /// `Content-Type: application/json`.
    pub fn call(&self, path: &str, body: String) -> Option<ServerFnFuture> {
        self.routes
            .iter()
            .find(|r| r.path == path)
            .map(|r| (r.handler)(body))
    }
}

#[doc(hidden)]
pub fn __write_arg<T: Transfer>(out: &mut String, name: &str, value: &T) {
    out.push(if out.is_empty() { '{' } else { ',' });
    write_json_str(out, name);
    out.push(':');
    value.write_json(out);
}

#[doc(hidden)]
pub fn __bad_args<T: Transfer>() -> String {
    Result::<T, ServerFnError>::Err(ServerFnError::new("invalid arguments")).to_transfer()
}

/// Call a server function from the browser.
#[doc(hidden)]
pub async fn __call<T: Transfer>(path: &str, mut body: String) -> Result<T, ServerFnError> {
    if body.is_empty() {
        body.push('{');
    }
    body.push('}');
    let res = lumivy_web::fetch_text("POST", path, Some(body), "application/json")
        .await
        .map_err(|e| ServerFnError::new(format!("network error: {e}")))?;
    match Result::<T, ServerFnError>::from_transfer(&res.body) {
        Some(r) => r,
        None if res.status != 200 => Err(ServerFnError::new(format!(
            "server function {path} failed with HTTP {}",
            res.status
        ))),
        None => Err(ServerFnError::new(format!(
            "server function {path} sent an unreadable reply"
        ))),
    }
}

/// Define a server function.
///
/// The function must be `async` and return `Result<T, ServerFnError>`, and
/// every argument and `T` must implement [`Transfer`]. The body only
/// compiles on native targets; in the browser the same signature sends a
/// request. The macro also defines a module with the function's name that
/// holds `PATH` and, on native targets, `route()`.
///
/// The future of the body must be `Send`, so it runs on threaded servers.
#[macro_export]
macro_rules! server_fn {
    (
        $(#[$meta:meta])*
        $vis:vis async fn $name:ident ( $($arg:ident : $ty:ty),* $(,)? )
            -> Result<$ok:ty, $err:ty> $body:block
    ) => {
        #[cfg(not(target_arch = "wasm32"))]
        $(#[$meta])*
        $vis async fn $name($($arg: $ty),*) -> Result<$ok, $err> $body

        #[cfg(target_arch = "wasm32")]
        $(#[$meta])*
        $vis async fn $name($($arg: $ty),*) -> Result<$ok, $err> {
            #[allow(unused_mut)]
            let mut body = String::new();
            $($crate::server::__write_arg(&mut body, stringify!($arg), &$arg);)*
            $crate::server::__call::<$ok>($name::PATH, body).await
        }

        #[allow(non_snake_case, dead_code)]
        $vis mod $name {
            #[allow(unused_imports)]
            use super::*;

            /// HTTP path of this server function.
            pub const PATH: &str = concat!("/_lumivy/fn/", module_path!());

            /// Route for [`ServerFns`]($crate::server::ServerFns).
            #[cfg(not(target_arch = "wasm32"))]
            pub fn route() -> $crate::server::ServerFnRoute {
                $crate::server::ServerFnRoute {
                    path: PATH,
                    handler: handle,
                }
            }

            #[cfg(not(target_arch = "wasm32"))]
            fn handle(body: String) -> $crate::server::ServerFnFuture {
                Box::pin(async move {
                    let parsed = (|| {
                        let mut r = $crate::transfer::JsonReader::new(&body);
                        $(let mut $arg: Option<$ty> = None;)*
                        r.object(|key, r| {
                            match key {
                                $(stringify!($arg) => {
                                    $arg = Some(<$ty as $crate::Transfer>::read_json(r)?);
                                })*
                                _ => r.skip_value()?,
                            }
                            Some(())
                        })?;
                        r.finish()?;
                        Some(($(match $arg {
                            Some(v) => v,
                            None => <$ty as $crate::Transfer>::missing()?,
                        },)*))
                    })();
                    match parsed {
                        Some(($($arg,)*)) => {
                            let result: Result<$ok, $crate::server::ServerFnError> =
                                super::$name($($arg),*).await;
                            $crate::Transfer::to_transfer(&result)
                        }
                        None => $crate::server::__bad_args::<$ok>(),
                    }
                })
            }
        }
    };
}
