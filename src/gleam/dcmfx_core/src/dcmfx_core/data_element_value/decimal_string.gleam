//// Work with the DICOM `DecimalString` value representation.

import dcmfx_core/data_error.{type DataError}
import dcmfx_core/internal/bit_array_utils
import dcmfx_core/internal/utils
import gleam/bit_array
import gleam/float
import gleam/list
import gleam/result
import gleam/string
import ieee_float.{type IEEEFloat}

/// Converts a `DecimalString` value to a list of floats.
///
/// Infinity isn't valid in a `DecimalString`, however some software writes it
/// anyway, so for compatibility the following are accepted, case-insensitively
/// and with an optional leading sign: `inf`, `infinity`, and `1.#INF`. The
/// latter is how older Microsoft C runtimes print infinity, and it may have
/// trailing zeros, e.g. `1.#INF00`. `nan` is also accepted.
///
pub fn from_bytes(bytes: BitArray) -> Result(List(IEEEFloat), DataError) {
  let decimal_string =
    bytes
    |> bit_array.to_string
    |> result.replace_error(data_error.new_value_invalid(
      "DecimalString is invalid UTF-8",
    ))
  use decimal_string <- result.try(decimal_string)

  let decimal_string = utils.trim_ascii(decimal_string, 0x00)

  decimal_string
  |> string.split("\\")
  |> list.map(string.trim)
  |> list.filter(fn(s) { !string.is_empty(s) })
  |> list.map(parse_float)
  |> result.all
  |> result.map_error(fn(_) {
    data_error.new_value_invalid(
      "DecimalString is invalid: '" <> decimal_string <> "'",
    )
  })
}

fn parse_float(s: String) -> Result(IEEEFloat, Nil) {
  case parse_non_finite(s) {
    Ok(f) -> Ok(f)
    Error(Nil) -> s |> utils.smart_parse_float |> result.map(ieee_float.finite)
  }
}

fn parse_non_finite(s: String) -> Result(IEEEFloat, Nil) {
  let #(infinity, s) = case string.lowercase(s) {
    "-" <> s -> #(ieee_float.negative_infinity(), s)
    "+" <> s | s -> #(ieee_float.positive_infinity(), s)
  }

  case s {
    "inf" | "infinity" -> Ok(infinity)
    "nan" -> Ok(ieee_float.nan())
    "1.#inf" <> padding ->
      case utils.trim_ascii_end(padding, 0x30) {
        "" -> Ok(infinity)
        _ -> Error(Nil)
      }
    _ -> Error(Nil)
  }
}

/// Converts a list of floats to a `DecimalString` value. Non-finite values
/// aren't valid in a `DecimalString`, and are written as `inf`, `-inf`, and
/// `NaN`.
///
pub fn to_bytes(values: List(IEEEFloat)) -> BitArray {
  values
  |> list.map(fn(f) {
    case ieee_float.to_finite(f) {
      Ok(f) -> finite_float_to_string(f)
      Error(_) ->
        case ieee_float.is_nan(f), f == ieee_float.positive_infinity() {
          True, _ -> "NaN"
          False, True -> "inf"
          False, False -> "-inf"
        }
    }
  })
  |> string.join("\\")
  |> bit_array.from_string
  |> bit_array_utils.pad_to_even_length(0x20)
}

fn finite_float_to_string(f: Float) -> String {
  let value = float_to_shortest_string(f)

  // When exponential notation isn't in use, trim unnecessary zeros and decimal
  // point characters from the end of the string
  case string.contains(value, "e") {
    True -> value
    False ->
      value
      |> utils.trim_ascii_end(0x30)
      |> utils.trim_ascii_end(0x2E)
      |> string.slice(0, 16)
  }
}

@external(javascript, "./decimal_string_ffi.mjs", "float_to_shortest_string")
fn float_to_shortest_string(f: Float) -> String {
  float.to_string(f)
}
