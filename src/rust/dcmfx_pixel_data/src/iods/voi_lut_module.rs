#[cfg(not(feature = "std"))]
use alloc::{
  format,
  string::{String, ToString},
  vec,
  vec::Vec,
};

use dcmfx_core::{
  DataElementTag, DataElementValue, DataError, DataSet, DataSetPath, IodModule,
  ValueRepresentation, dictionary,
};

use crate::LookupTable;

/// The attributes of the VOI LUT Module, which describe a Value Of Interest
/// (VOI) LUT that is used to define how grayscale pixel data samples are
/// visualized.
///
/// A VOI LUT can contain multiple LUTs and multiple windows, however only one
/// of these is applied at at time.
///
/// Ref: PS3.3 C.11.2.
///
#[derive(Clone, Debug, PartialEq)]
pub struct VoiLutModule {
  /// The grayscale LUTs for this VOI LUT.
  pub luts: Vec<LookupTable>,

  /// The windows for this VOI LUT.
  pub windows: Vec<VoiWindow>,
}

impl IodModule for VoiLutModule {
  fn is_iod_module_data_element(
    tag: DataElementTag,
    _vr: ValueRepresentation,
    _length: Option<u32>,
    path: &DataSetPath,
  ) -> bool {
    if path.last_sequence_tag() == Ok(dictionary::VOILUT_SEQUENCE.tag) {
      tag == dictionary::LUT_DESCRIPTOR.tag
        || tag == dictionary::LUT_EXPLANATION.tag
        || tag == dictionary::LUT_DATA.tag
    } else {
      tag == dictionary::VOILUT_SEQUENCE.tag
        || tag == dictionary::WINDOW_CENTER.tag
        || tag == dictionary::WINDOW_WIDTH.tag
        || tag == dictionary::WINDOW_CENTER_WIDTH_EXPLANATION.tag
        || tag == dictionary::VOILUT_FUNCTION.tag
    }
  }

  fn iod_module_highest_tag() -> DataElementTag {
    dictionary::VOILUT_FUNCTION.tag
  }

  fn from_data_set(data_set: &DataSet) -> Result<Self, DataError> {
    let luts = if let Ok(luts_sequence) =
      data_set.get_sequence_items(dictionary::VOILUT_SEQUENCE.tag)
    {
      luts_sequence
        .iter()
        .map(|lut| {
          LookupTable::from_data_set(
            lut,
            dictionary::LUT_DESCRIPTOR.tag,
            dictionary::LUT_DATA.tag,
            None,
            Some(dictionary::LUT_EXPLANATION.tag),
          )
        })
        .collect::<Result<Vec<_>, DataError>>()?
    } else {
      vec![]
    };

    let windows = VoiWindow::from_data_set(data_set)?;

    Ok(Self { luts, windows })
  }
}

impl VoiLutModule {
  /// Returns if this VOI LUT specifies either a grayscale LUT or a VOI window.
  /// Empty VOI LUTs return values unchanged from [`Self::apply()`].
  ///
  pub fn is_empty(&self) -> bool {
    self.luts.is_empty() && self.windows.is_empty()
  }

  /// Returns the grayscale LUTs specified in this VOI LUT, if any.
  ///
  pub fn luts(&self) -> &[LookupTable] {
    &self.luts
  }

  /// Returns the windows specified in this VOI LUT, if any.
  ///
  pub fn windows(&self) -> &[VoiWindow] {
    &self.windows
  }

  /// Applies this VOI LUT to an input value. If there are any grayscale LUTs
  /// specified then the first one is used, otherwise if there are any windows
  /// specified then the first one is used. If there are no grayscale LUTs and
  /// no windows then the input value is returned unaltered.
  ///
  pub fn apply(&self, x: f32) -> f32 {
    if let Some(lut) = self.luts.first() {
      lut.lookup_normalized(x.round() as i64)
    } else if let Some(window) = self.windows.first() {
      window.compute(x)
    } else {
      x
    }
  }
}

/// Describes a single VOI LUT windowing function that can be applied in order
/// to visualize pixel data.
///
/// Taken from the *'(0028,1050) Window Center'*, *'(0028,1051) Window Width'*,
/// *'(0028,1055) Window Center & Width Explanation'*, and *'(0028,1056) VOI LUT
/// Function'* data elements.
///
/// Ref: PS3.3 C.11.2.
///
#[derive(Clone, Debug, PartialEq)]
pub struct VoiWindow {
  center: f32,
  width: f32,
  explanation: String,
  function: VoiLutFunction,

  half_width: f32,
  one_over_width: f32,
}

impl VoiWindow {
  /// Creates [`VoiWindow`]s from the relevant data elements in a data set.
  ///
  pub fn from_data_set(
    data_set: &DataSet,
  ) -> Result<Vec<VoiWindow>, DataError> {
    if !data_set.has(dictionary::WINDOW_CENTER.tag) {
      return Ok(vec![]);
    }

    let centers = data_set.get_floats(dictionary::WINDOW_CENTER.tag)?;
    let widths = data_set.get_floats(dictionary::WINDOW_WIDTH.tag)?;

    // Explanations are optional. Any that are missing are treated as blank, and
    // any extras are ignored.
    let explanations =
      if data_set.has(dictionary::WINDOW_CENTER_WIDTH_EXPLANATION.tag) {
        data_set.get_strings(dictionary::WINDOW_CENTER_WIDTH_EXPLANATION.tag)?
      } else {
        vec![]
      };

    // Read VOI LUT Function without regard for the specified VR. This makes it
    // readable evevn if the VR is 'OB', which is out of spec but has been
    // observed in the wild from Siemens AXIOM-Artis modalities.
    let function = if let Ok(bytes) =
      data_set.get_value_bytes(dictionary::VOILUT_FUNCTION.tag)
    {
      let value = DataElementValue::new_binary_unchecked(
        ValueRepresentation::CodeString,
        bytes.clone(),
      );

      match value.get_optional_string()? {
        Some(function) => VoiLutFunction::from_string(function)?,
        None => VoiLutFunction::Linear,
      }
    } else {
      VoiLutFunction::Linear
    };

    if centers.len() != widths.len() {
      return Err(DataError::new_value_invalid(
        "The number of VOI window widths and centers is inconsistent"
          .to_string(),
      ));
    }

    let mut windows = vec![];

    for i in 0..centers.len() {
      let center = centers[i] as f32;
      let width = widths[i] as f32;
      let explanation = explanations.get(i).copied().unwrap_or("").to_string();

      windows.push(VoiWindow::new(center, width, explanation, function));
    }

    Ok(windows)
  }

  /// Creates a new [`VoiWindow`] from the given values.
  ///
  pub fn new(
    center: f32,
    width: f32,
    explanation: String,
    function: VoiLutFunction,
  ) -> VoiWindow {
    // Precompute center adjustment for the Linear function
    let center = match function {
      VoiLutFunction::Linear => center - 0.5,
      _ => center,
    };

    // Ensure that the width value is valid and avoids a divide by zero
    let width = match function {
      VoiLutFunction::Linear => width.max(1.001),
      _ => width.max(0.001),
    };

    // Precompute window half width
    let half_width = match function {
      VoiLutFunction::Linear => (width - 1.0) / 2.0,
      VoiLutFunction::LinearExact | VoiLutFunction::Sigmoid => width / 2.0,
    };

    // Precompute one over the width
    let one_over_width = match function {
      VoiLutFunction::Linear => 1.0 / (width - 1.0),
      VoiLutFunction::LinearExact | VoiLutFunction::Sigmoid => 1.0 / width,
    };

    Self {
      center,
      width,
      explanation,
      function,
      half_width,
      one_over_width,
    }
  }

  /// Applies this VOI window to an input value, into an output range of 0-1.
  ///
  pub fn compute(&self, x: f32) -> f32 {
    let x = x - self.center;

    match self.function {
      VoiLutFunction::Linear | VoiLutFunction::LinearExact => {
        (0.5 + x * self.one_over_width).clamp(0.0, 1.0)
      }

      VoiLutFunction::Sigmoid => {
        1.0 / (1.0 + f32::exp(-4.0 * x * self.one_over_width))
      }
    }
  }
}

/// A VOI LUT function that uses the values of *'(0028,1050) Window Center'* and
/// *'(0028,1051) Window Width'* to convert from stored pixel values (after any
/// Modality LUT or Rescale Slope and Intercept specified in the IOD have been
/// applied) to values to be displayed.
///
/// Ref: PS3.3 C.11.2.1.3.
///
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VoiLutFunction {
  /// A linear conversion. This is the default function if none is specified.
  ///
  /// Ref: PS3.3 C.11.2.1.2.1.
  ///
  Linear,

  /// A linear conversion that has slightly more accurate rounding behavior.
  ///
  /// Ref: PS3.3 C.11.2.1.3.2.
  ///
  LinearExact,

  /// A sigmoidal curve conversion.
  ///
  /// Ref: PS3.3 C.11.2.1.3.1.
  ///
  Sigmoid,
}

impl VoiLutFunction {
  /// Creates a [`VoiLutFunction`] from a string value.
  ///
  pub fn from_string(s: &str) -> Result<Self, DataError> {
    match s {
      "LINEAR" => Ok(Self::Linear),
      "LINEAR_EXACT" => Ok(Self::LinearExact),
      "SIGMOID" => Ok(Self::Sigmoid),

      _ => Err(
        DataError::new_value_invalid(format!(
          "VOI LUT Function '{s}' is invalid"
        ))
        .with_path(&DataSetPath::new_with_data_element(
          dictionary::VOILUT_FUNCTION.tag,
        )),
      ),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn linear_compute() {
    let window =
      VoiWindow::new(2048.0, 4096.0, "".to_string(), VoiLutFunction::Linear);

    assert_eq!(window.compute(0.0), 0.0);
    assert_eq!(window.compute(4095.0), 1.0);
    assert_eq!(window.compute(2000.0), 0.4884005);
  }

  #[test]
  fn linear_exact_compute() {
    let window = VoiWindow::new(
      2000.0,
      1000.0,
      "".to_string(),
      VoiLutFunction::LinearExact,
    );

    assert_eq!(window.compute(1500.0), 0.0);
    assert_eq!(window.compute(2500.0), 1.0);
    assert_eq!(window.compute(1800.0), 0.3);
  }

  #[test]
  fn sigmoid_compute() {
    let window =
      VoiWindow::new(2000.0, 1000.0, "".to_string(), VoiLutFunction::Sigmoid);

    assert_eq!(window.compute(1500.0), 0.11920292);
    assert_eq!(window.compute(2500.0), 0.880797);
    assert_eq!(window.compute(1800.0), 0.3100255);

    assert_eq!(window.compute(1000000000.0), 1.0);
  }

  #[test]
  fn single_voi_lut_function_applies_to_all_windows() {
    let mut data_set = DataSet::new();
    data_set
      .insert_float_value(&dictionary::WINDOW_CENTER, &[2205.0, 2173.0, 2244.0])
      .unwrap();
    data_set
      .insert_float_value(&dictionary::WINDOW_WIDTH, &[707.0, 634.0, 797.0])
      .unwrap();
    data_set
      .insert_string_value(
        &dictionary::WINDOW_CENTER_WIDTH_EXPLANATION,
        &["NORMAL", "HARDER", "SOFTER"],
      )
      .unwrap();
    data_set
      .insert_string_value(&dictionary::VOILUT_FUNCTION, &["SIGMOID"])
      .unwrap();

    let windows = VoiWindow::from_data_set(&data_set).unwrap();

    assert_eq!(windows.len(), 3);
    assert!(
      windows
        .iter()
        .all(|window| window.function == VoiLutFunction::Sigmoid)
    );
  }

  #[test]
  fn zero_length_voi_lut_function_is_linear() {
    let mut data_set = DataSet::new();
    data_set
      .insert_float_value(&dictionary::WINDOW_CENTER, &[40.0, 400.0])
      .unwrap();
    data_set
      .insert_float_value(&dictionary::WINDOW_WIDTH, &[80.0, 2000.0])
      .unwrap();
    data_set
      .insert_string_value(&dictionary::VOILUT_FUNCTION, &[""])
      .unwrap();

    let windows = VoiWindow::from_data_set(&data_set).unwrap();

    assert_eq!(windows.len(), 2);
    assert!(
      windows
        .iter()
        .all(|window| window.function == VoiLutFunction::Linear)
    );
  }

  #[test]
  fn missing_explanations_are_blank() {
    let cases: [(&[&str], [&str; 3]); 3] = [
      (&["BONE"], ["BONE", "", ""]),
      (&["BONE", "BRAIN"], ["BONE", "BRAIN", ""]),
      (
        &["BONE", "BRAIN", "LUNG", "ABDOMEN"],
        ["BONE", "BRAIN", "LUNG"],
      ),
    ];

    for (explanations, expected) in cases {
      let mut data_set = DataSet::new();
      data_set
        .insert_float_value(&dictionary::WINDOW_CENTER, &[40.0, 400.0, 50.0])
        .unwrap();
      data_set
        .insert_float_value(&dictionary::WINDOW_WIDTH, &[80.0, 2000.0, 350.0])
        .unwrap();
      data_set
        .insert_string_value(
          &dictionary::WINDOW_CENTER_WIDTH_EXPLANATION,
          explanations,
        )
        .unwrap();

      let windows = VoiWindow::from_data_set(&data_set).unwrap();

      assert_eq!(
        windows
          .iter()
          .map(|window| window.explanation.as_str())
          .collect::<Vec<_>>(),
        expected
      );
    }
  }

  #[test]
  fn voi_lut_function_from_string() {
    assert_eq!(
      VoiLutFunction::from_string("LINEAR"),
      Ok(VoiLutFunction::Linear)
    );
    assert_eq!(
      VoiLutFunction::from_string("LINEAR_EXACT"),
      Ok(VoiLutFunction::LinearExact)
    );
    assert_eq!(
      VoiLutFunction::from_string("SIGMOID"),
      Ok(VoiLutFunction::Sigmoid)
    );
    assert!(VoiLutFunction::from_string("OTHER").is_err());
  }
}
