//! Machine configuration: scan field geometry, red-pointer port and laser profile.

use crate::field::Field;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MachineConfig {
    pub field_mm: f64,
    pub swap_xy: bool,
    pub negate_x: bool,
    pub negate_y: bool,
    pub offset_mm: (f64, f64),
    /// Output port that drives the red guide beam (OUT0 on the TBK 958M).
    pub red_port: u8,
    /// Laser profile id, see `profile::by_id`.
    pub profile: String,
    pub calibrated: bool,
}

impl Default for MachineConfig {
    fn default() -> Self {
        MachineConfig {
            field_mm: 208.0,
            swap_xy: true,
            negate_x: false,
            negate_y: false,
            offset_mm: (0.0, 0.0),
            red_port: 0,
            profile: "tbk-dpss".into(),
            calibrated: false,
        }
    }
}

impl MachineConfig {
    /// Read the prototype's `machine.json` (`offset_mm` is `[x, y]`). Missing
    /// keys keep their defaults; keys of the wrong type are an error.
    pub fn from_prototype_json(s: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("machine.json: {e}"))?;
        let obj = v.as_object().ok_or("machine.json: expected an object")?;
        let mut c = MachineConfig::default();
        let num = |k: &str| -> Result<Option<f64>, String> {
            match obj.get(k) {
                None => Ok(None),
                Some(x) => x.as_f64().map(Some).ok_or(format!("machine.json: `{k}` must be a number")),
            }
        };
        let flag = |k: &str| -> Result<Option<bool>, String> {
            match obj.get(k) {
                None => Ok(None),
                Some(x) => x.as_bool().map(Some).ok_or(format!("machine.json: `{k}` must be true or false")),
            }
        };
        if let Some(x) = num("field_mm")? {
            c.field_mm = x;
        }
        if let Some(x) = flag("swap_xy")? {
            c.swap_xy = x;
        }
        if let Some(x) = flag("negate_x")? {
            c.negate_x = x;
        }
        if let Some(x) = flag("negate_y")? {
            c.negate_y = x;
        }
        if let Some(x) = flag("calibrated")? {
            c.calibrated = x;
        }
        if let Some(o) = obj.get("offset_mm") {
            let a = o.as_array().filter(|a| a.len() == 2).ok_or("machine.json: `offset_mm` must be [x, y]")?;
            let f = |i: usize| a[i].as_f64().ok_or("machine.json: `offset_mm` must hold numbers");
            c.offset_mm = (f(0)?, f(1)?);
        }
        Ok(c)
    }

    pub fn field(&self) -> Field {
        Field {
            size_mm: self.field_mm,
            offset_mm: self.offset_mm,
            negate: (self.negate_x, self.negate_y),
            swap_xy: self.swap_xy,
            ..Field::default()
        }
    }
}
