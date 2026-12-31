import dcmfx_core/data_element_value/decimal_string
import dcmfx_core/data_error
import gleam/bit_array
import gleam/list
import gleam/result
import ieee_float

pub fn from_bytes_test() {
  assert decimal_string.from_bytes(<<>>) == Ok([])

  assert decimal_string.from_bytes(<<"  1.2">>) == Ok([ieee_float.finite(1.2)])

  assert decimal_string.from_bytes(<<"127.">>) == Ok([ieee_float.finite(127.0)])

  assert decimal_string.from_bytes(<<"-1024">>)
    == Ok([ieee_float.finite(-1024.0)])

  assert decimal_string.from_bytes(<<"  1.2\\4.5">>)
    == Ok([ieee_float.finite(1.2), ieee_float.finite(4.5)])

  assert decimal_string.from_bytes(<<"1.868344208e-10">>)
    == Ok([ieee_float.finite(1.868344208e-10)])

  assert decimal_string.from_bytes(<<"5e-2">>) == Ok([ieee_float.finite(0.05)])

  assert decimal_string.from_bytes(<<"-0">>) == Ok([ieee_float.finite(-0.0)])

  assert decimal_string.from_bytes(<<0xD0>>)
    == Error(data_error.new_value_invalid("DecimalString is invalid UTF-8"))

  assert decimal_string.from_bytes(<<"1.A">>)
    == Error(data_error.new_value_invalid("DecimalString is invalid: '1.A'"))
}

pub fn to_bytes_test() {
  assert decimal_string.to_bytes([]) == <<>>

  assert decimal_string.to_bytes([ieee_float.finite(0.0)]) == <<"0 ">>

  assert decimal_string.to_bytes([ieee_float.finite(1.2)]) == <<"1.2 ">>

  assert decimal_string.to_bytes([
      ieee_float.finite(1.2),
      ieee_float.finite(3.4),
    ])
    == <<"1.2\\3.4 ">>

  assert decimal_string.to_bytes([ieee_float.finite(1.868344208e-010)])
    == <<"1.868344208e-10 ">>

  assert decimal_string.to_bytes([ieee_float.finite(1.123456789123456)])
    == <<"1.12345678912345">>
}

pub fn from_bytes_non_finite_test() {
  let inf = ieee_float.positive_infinity()
  let neg_inf = ieee_float.negative_infinity()

  ["1.#INF", "+1.#INF", "1.#inf", "1.#INF00", "inf", "+Infinity"]
  |> list.each(fn(s) {
    assert decimal_string.from_bytes(bit_array.from_string(s)) == Ok([inf])
  })

  ["-1.#INF", "-1.#INF000", "-inf", "-INFINITY"]
  |> list.each(fn(s) {
    assert decimal_string.from_bytes(bit_array.from_string(s)) == Ok([neg_inf])
  })

  assert decimal_string.from_bytes(<<"1.5\\1.#INF \\-1.#INF">>)
    == Ok([ieee_float.finite(1.5), inf, neg_inf])

  let assert Ok([nan]) = decimal_string.from_bytes(<<"NaN ">>)
  assert ieee_float.is_nan(nan)

  ["1.#INF1", "2.#INF", "--1.#INF", "1.#IN", "1.#INé"]
  |> list.each(fn(s) {
    assert result.is_error(decimal_string.from_bytes(bit_array.from_string(s)))
  })
}

pub fn to_bytes_non_finite_test() {
  assert decimal_string.to_bytes([
      ieee_float.positive_infinity(),
      ieee_float.negative_infinity(),
      ieee_float.nan(),
    ])
    == <<"inf\\-inf\\NaN">>
}
