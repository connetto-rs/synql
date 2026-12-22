//! Submodule providing a struct defining the type required by some type found
//! in the postgres database schema.

mod builder;
mod traits_mask;
use std::{fmt::Debug, hash::Hash};

pub use builder::ExternalTypeBuilder;
use proc_macro2::Span;
use quote::{ToTokens, quote};
use sqlparser_expr_eval::sql_values::postgres::{
    BuiltinType, CastValue, Literal, cast_literal, number_constant,
};
pub use traits_mask::Trait;

use crate::structs::EnumVariant;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
/// Struct defining the type required by some type found in the postgres
/// database schema.
pub struct ExternalType {
    /// The diesel type defined within the crate compatible with the given
    /// postgres type.
    diesel_type: syn::Type,
    /// The rust type defined within the crate compatible with the given
    /// postgres type.
    rust_type: syn::Type,
    /// The postgres types which are compatible with the diesel and rust types
    /// defined within the crate.
    postgres_types: Vec<String>,
    /// The variants of a Rust enum standing for a PostgreSQL enum type, each
    /// with the label PostgreSQL spells it with, `None` for every other type.
    variants: Option<Vec<EnumVariant>>,
    /// The traits supported by the current type.
    traits: traits_mask::TraitsMask,
}

impl ExternalType {
    /// Inizializes a new `ExternalTypeBuilder`.
    #[must_use]
    pub fn new(diesel_type: syn::Type, rust_type: syn::Type) -> ExternalTypeBuilder {
        ExternalTypeBuilder::new(diesel_type, rust_type)
    }

    /// Returns the diesel type defined within the crate compatible with the
    /// given postgres type.
    #[must_use]
    pub fn diesel_type(&self) -> &syn::Type {
        &self.diesel_type
    }

    /// Returns the rust type defined within the crate compatible with the given
    /// postgres type.
    #[must_use]
    pub fn rust_type(&self) -> &syn::Type {
        &self.rust_type
    }

    /// Returns a reference over the postgres types which are compatible with
    /// the diesel and rust types defined within the crate.
    #[must_use]
    pub fn postgres_types(&self) -> &[String] {
        &self.postgres_types
    }

    /// Returns the variants of the Rust enum standing for a PostgreSQL enum
    /// type, in the order PostgreSQL sorts their labels, or an empty slice
    /// for every other type.
    #[must_use]
    pub fn variants(&self) -> &[EnumVariant] {
        self.variants.as_deref().unwrap_or_default()
    }

    /// Returns whether the type is a Rust enum standing for a PostgreSQL enum
    /// type.
    #[must_use]
    pub fn is_enum(&self) -> bool {
        self.variants.is_some()
    }

    /// Returns whether the type is a `Unit` type.
    #[must_use]
    pub fn is_unit(&self) -> bool {
        self.rust_type.to_token_stream().to_string() == "()"
    }

    /// Returns whether the Rust type associated with the current `ExternalType`
    /// supports the given trait.
    ///
    /// # Arguments
    ///
    /// * `trait_ref` - The trait to check support for.
    #[must_use]
    pub fn supports(&self, trait_ref: Trait) -> bool {
        self.traits.supports(trait_ref)
    }

    /// Returns whether the current `ExternalType` is compatible with the given
    /// postgres type.
    ///
    /// # Arguments
    /// * `postgres_type` - The postgres type to check compatibility with.
    #[must_use]
    pub fn is_compatible_with(&self, postgres_type: &str) -> bool {
        self.postgres_types.iter().any(|t| t.eq_ignore_ascii_case(postgres_type))
    }

    /// Returns the tokens of the value of the external type that PostgreSQL
    /// 18 reads the literal as, a quoted literal by the input function of the
    /// type and a numeric constant as its exact value, the label of a
    /// PostgreSQL enum type as its variant.
    ///
    /// # Errors
    ///
    /// Returns [`LiteralError::NotANumber`] for a float NaN, which PostgreSQL
    /// orders above every other float while Rust leaves it unordered, and
    /// [`LiteralError::Unrepresentable`] for a literal the type holds no value
    /// of.
    pub(crate) fn cast(
        &self,
        literal: Literal<'_>,
    ) -> Result<proc_macro2::TokenStream, LiteralError> {
        let rust_type = &self.rust_type;
        if self.is_enum() {
            let Literal::Quoted(label) = literal else {
                return Err(LiteralError::Unrepresentable);
            };
            let variant = self
                .variants()
                .iter()
                .find(|variant| variant.label() == label)
                .ok_or(LiteralError::Unrepresentable)?;
            let ident = variant.ident();
            return Ok(quote! { #rust_type::#ident });
        }
        let spelling = rust_type.to_token_stream().to_string();
        let target = match spelling.as_str() {
            "String" | "str" => {
                let Literal::Quoted(text) = literal else {
                    return Err(LiteralError::Unrepresentable);
                };
                return Ok(quote! { #text });
            }
            "bool" => Some(BuiltinType::Boolean),
            "i16" => Some(BuiltinType::Smallint),
            "i32" | "usize" | "isize" => Some(BuiltinType::Integer),
            "i64" => Some(BuiltinType::Bigint),
            "f32" => Some(BuiltinType::Real),
            "f64" => Some(BuiltinType::DoublePrecision),
            ":: rosetta_uuid :: Uuid" => Some(BuiltinType::Uuid),
            _ => None,
        };
        let value = match (literal, target) {
            (
                Literal::Number(number),
                Some(target @ (BuiltinType::Real | BuiltinType::DoublePrecision)),
            ) => cast_literal(Literal::Number(number), target),
            (Literal::Number(number), _) => number_constant(number),
            (Literal::Quoted(text), Some(target)) => cast_literal(Literal::Quoted(text), target),
            (Literal::Quoted(_), None) => return Err(LiteralError::Unrepresentable),
        }
        .map_err(|_| LiteralError::Unrepresentable)?;
        match value {
            CastValue::Boolean(value) if spelling == "bool" => Ok(quote! { #value }),
            CastValue::Smallint(value) => integer_tokens(value.into(), &spelling),
            CastValue::Integer(value) => integer_tokens(value.into(), &spelling),
            CastValue::Bigint(value) => integer_tokens(value, &spelling),
            CastValue::Numeric(value) if value.is_integral() => {
                integer_tokens(
                    value.to_i64_rounded().ok_or(LiteralError::Unrepresentable)?,
                    &spelling,
                )
            }
            CastValue::Float4(value) if spelling == "f32" => float_tokens(value.value(), rust_type),
            CastValue::Float8(value) if spelling == "f64" => float_tokens(value.value(), rust_type),
            CastValue::Uuid(uuid) if target == Some(BuiltinType::Uuid) => {
                let bytes = uuid
                    .as_bytes()
                    .map(|byte| syn::LitInt::new(&format!("{byte:#04x}"), Span::call_site()));
                Ok(quote! { #rust_type::from([#(#bytes),*]) })
            }
            _ => Err(LiteralError::Unrepresentable),
        }
    }

    /// Returns true if the `ExternalType` is of boolean type.
    #[must_use]
    pub fn is_bool(&self) -> bool {
        self.rust_type().to_token_stream().to_string() == "bool"
    }

    /// Returns true if the `ExternalType` is of numeric type.
    #[must_use]
    pub fn is_numeric(&self) -> bool {
        matches!(
            self.rust_type().to_token_stream().to_string().as_str(),
            "i8" | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "f32"
                | "f64"
        )
    }
}

/// Why a literal has no value of an external type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiteralError {
    /// A float NaN, which PostgreSQL orders above every other float while
    /// Rust leaves it unordered.
    NotANumber,
    /// A literal the type holds no value of.
    Unrepresentable,
}

/// Returns the tokens of the integer as the Rust integer type spelled
/// `rust_type`.
fn integer_tokens(value: i64, rust_type: &str) -> Result<proc_macro2::TokenStream, LiteralError> {
    /// Returns the tokens of the integer as `T`, if `T` holds it.
    fn typed<T: TryFrom<i64> + ToTokens>(value: i64) -> Option<proc_macro2::TokenStream> {
        T::try_from(value).ok().map(|value| value.to_token_stream())
    }
    match rust_type {
        "i16" => typed::<i16>(value),
        "u16" => typed::<u16>(value),
        "i32" => typed::<i32>(value),
        "u32" => typed::<u32>(value),
        "i64" => typed::<i64>(value),
        "u64" => typed::<u64>(value),
        "isize" => typed::<isize>(value),
        "usize" => typed::<usize>(value),
        "i128" => typed::<i128>(value),
        "u128" => typed::<u128>(value),
        _ => None,
    }
    .ok_or(LiteralError::Unrepresentable)
}

/// Returns the tokens of the float of the Rust float type spelled
/// `rust_type`.
fn float_tokens<F>(
    value: F,
    rust_type: &syn::Type,
) -> Result<proc_macro2::TokenStream, LiteralError>
where
    F: ToTokens + Into<f64> + Copy,
{
    let float: f64 = value.into();
    if float.is_nan() {
        Err(LiteralError::NotANumber)
    } else if float.is_infinite() && float.is_sign_positive() {
        Ok(quote! { #rust_type::INFINITY })
    } else if float.is_infinite() {
        Ok(quote! { #rust_type::NEG_INFINITY })
    } else {
        Ok(value.to_token_stream())
    }
}
