use proc_macro::TokenStream;
use quote::quote;
use syn::{parse::Parse, parse::ParseStream, parse_macro_input, Ident, ItemFn, Lit, Token};

/// One day.
const DEFAULT_TTL_SECS: u64 = 24 * 60 * 60;

/// --------------------------------
/// Cache macro configuration
/// --------------------------------
#[derive(Debug, Clone)]
struct CacheConfig {
    parent: String,
    ttl_secs: Option<u64>,
    offline_fallback: bool,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self { parent: "default".to_string(), ttl_secs: Some(DEFAULT_TTL_SECS), offline_fallback: false }
    }
}

/// --------------------------------
/// Attribute parser (STRICT)
/// --------------------------------
impl Parse for CacheConfig {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut config = CacheConfig::default();

        while !input.is_empty() {
            let key: Ident = input.parse()?;

            if key == "offline_fallback" {
                config.offline_fallback = true;

                if !input.is_empty() {
                    input.parse::<Token![,]>()?;
                }

                continue;
            }

            input.parse::<Token![=]>()?;

            match key.to_string().as_str() {
                "parent" => {
                    let Lit::Str(s) = input.parse()? else {
                        return Err(syn::Error::new_spanned(key, "expected string literal for `parent`"));
                    };
                    config.parent = s.value();
                }

                "ttl_secs" => {
                    let Lit::Int(i) = input.parse()? else {
                        return Err(syn::Error::new_spanned(key, "expected integer literal for `ttl_secs`"));
                    };

                    config.ttl_secs = Some(i.base10_parse()?);
                }

                other => {
                    return Err(syn::Error::new_spanned(key, format!("unknown cache attribute: `{other}`")));
                }
            }

            if input.peek(Token![,]) {
                let _ = input.parse::<Token![,]>();
            }
        }

        Ok(config)
    }
}

/// --------------------------------
/// Persistent file-system cache for function results.
///
/// This macro wraps a function and caches its result on disk using a deterministic key
/// derived from the function name + arguments.
///
/// ## Behavior
///
/// - On first call: executes function and stores result in:
///   `.kable/cache/<parent>/<hash>.bin`
/// - On subsequent calls:
///   - returns cached value if present
///   - TTL not expired
///   - entry format valid
/// - Otherwise recomputes and overwrites cache entry
///
/// ## Cache structure
///
/// <pre>
/// .kable/
///   cache/
///     &lt;parent&gt;/
///       &lt;hash(args)&gt;.bin
/// </pre>
///
/// ## Attributes
///
/// - `parent = "name"`: cache namespace/group
/// - `ttl_secs = 60`: time-to-live in seconds, one day by default
/// - `offline_fallback`: return an expired result when computing a new one fails. Only for data from the network:
///   for local files this would hide that they are damaged
///
/// ## Example
///
/// ```ignore
/// #[persistent_cache(parent = "versions", ttl_secs = 300)]
/// async fn get_versions() -> Result<Vec<String>, String> {
///     fetch_versions_from_network().await
/// }
/// ```
///
/// ## Notes
///
/// - Function arguments must be plain names, and implement `serde::Serialize` and `Clone`
/// - Cache is async-safe and uses per-key locking
/// - Requires runtime: `crate::system::cache::__macro_get_or_compute`
pub fn persistent_cache(attr: TokenStream, item: TokenStream) -> TokenStream {
    let input_fn = parse_macro_input!(item as ItemFn);

    let config: CacheConfig = if attr.is_empty() { CacheConfig::default() } else { parse_macro_input!(attr as CacheConfig) };

    let vis = &input_fn.vis;
    let sig = &input_fn.sig;
    let attrs = &input_fn.attrs;
    let block = &input_fn.block;

    let fn_name = sig.ident.to_string();
    let parent = config.parent;
    let ttl = config.ttl_secs;
    let ttl_expr = match ttl {
        Some(v) => quote! { Some(#v) },
        None => quote! { None },
    };

    let inputs = &sig.inputs;

    let arg_names: Vec<&Ident> = match inputs.iter().map(argument_name).collect::<syn::Result<_>>() {
        Ok(names) => names,
        Err(error) => return error.into_compile_error().into(),
    };

    let offline_fallback = config.offline_fallback;

    let expanded = quote! {
        #(#attrs)*
        #vis #sig {
            let __cache_args = (
                #(#arg_names.clone(),)*
            );

            crate::system::cache::__macro_get_or_compute(
                #parent,
                ( #fn_name, __cache_args ),
                #ttl_expr,
                #offline_fallback,
                || async move #block
            ).await
        }
    };

    TokenStream::from(expanded)
}

/// Every argument has to be part of the cache key, or different calls would share one result.
fn argument_name(argument: &syn::FnArg) -> syn::Result<&Ident> {
    match argument {
        syn::FnArg::Receiver(receiver) => Err(syn::Error::new_spanned(receiver, "`persistent_cache` does not support methods with `self`")),
        syn::FnArg::Typed(typed) => match &*typed.pat {
            syn::Pat::Ident(name) => Ok(&name.ident),
            pattern => Err(syn::Error::new_spanned(pattern, "`persistent_cache` only supports arguments with a plain name")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn rejects_arguments_that_would_be_missing_from_the_key() {
        let function: ItemFn = parse_quote! { async fn example(&self, mut name: String, (a, b): (u8, u8)) {} };
        let names: Vec<_> = function.sig.inputs.iter().map(|argument| argument_name(argument).ok().map(ToString::to_string)).collect();

        assert_eq!(names, [None, Some("name".to_string()), None]);
    }

    #[test]
    fn parses_attributes() {
        let config: CacheConfig =
            syn::parse_str(r#"parent = "versions", offline_fallback, ttl_secs = 5"#).expect("the attributes are valid");

        assert_eq!((config.parent.as_str(), config.ttl_secs, config.offline_fallback), ("versions", Some(5), true));
        assert!(syn::parse_str::<CacheConfig>("unknown = 1").is_err());
    }
}
