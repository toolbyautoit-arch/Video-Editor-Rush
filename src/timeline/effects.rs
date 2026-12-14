use super::model::invalid;
use super::*;
impl Scalar {
    pub fn constant(value: i32) -> Self {
        Self {
            value,
            keys: vec![],
        }
    }
    pub fn sample(&self, at: Frame) -> Result<i32, Error> {
        if self.keys.len() > 256 {
            return Err(Error::Limit("256 keys per scalar".into()));
        }
        if self.keys.iter().any(|k| k.at.0 < 0) || self.keys.windows(2).any(|p| p[0].at >= p[1].at)
        {
            return Err(invalid(
                "keyframe times must be nonnegative and strictly increasing",
            ));
        }
        let Some(first) = self.keys.first() else {
            return Ok(self.value);
        };
        if at < first.at {
            return Ok(self.value);
        }
        let index = self.keys.partition_point(|k| k.at <= at) - 1;
        let left = &self.keys[index];
        let Some(right) = self.keys.get(index + 1) else {
            return Ok(left.value);
        };
        if left.interpolation == Interpolation::Hold {
            return Ok(left.value);
        }
        let delta = i128::from(right.value) - i128::from(left.value);
        let value = i128::from(left.value)
            + delta * i128::from(at.0 - left.at.0) / i128::from(right.at.0 - left.at.0);
        i32::try_from(value).map_err(|_| Error::Overflow)
    }
}
impl Effects {
    pub fn neutral(length: Frame) -> Self {
        Self {
            enabled: true,
            audio_muted: false,
            offset: Frame(0),
            length,
            opacity: Scalar::constant(1_000_000),
            volume: Scalar::constant(0),
            x: Scalar::constant(0),
            y: Scalar::constant(0),
            scale: Scalar::constant(1_000_000),
            rotation: Scalar::constant(0),
            brightness: Scalar::constant(0),
            contrast: Scalar::constant(1_000_000),
            saturation: Scalar::constant(1_000_000),
            fade_in: Frame(0),
            fade_out: Frame(0),
            crop: Crop::default(),
            grayscale: false,
            sepia: false,
            blur: 0,
            sharpen: 0,
        }
    }
    pub fn scalar(&self, p: Property) -> &Scalar {
        match p {
            Property::Opacity => &self.opacity,
            Property::Volume => &self.volume,
            Property::PositionX => &self.x,
            Property::PositionY => &self.y,
            Property::Scale => &self.scale,
            Property::Rotation => &self.rotation,
            Property::Brightness => &self.brightness,
            Property::Contrast => &self.contrast,
            Property::Saturation => &self.saturation,
        }
    }
    pub fn scalar_mut(&mut self, p: Property) -> &mut Scalar {
        match p {
            Property::Opacity => &mut self.opacity,
            Property::Volume => &mut self.volume,
            Property::PositionX => &mut self.x,
            Property::PositionY => &mut self.y,
            Property::Scale => &mut self.scale,
            Property::Rotation => &mut self.rotation,
            Property::Brightness => &mut self.brightness,
            Property::Contrast => &mut self.contrast,
            Property::Saturation => &mut self.saturation,
        }
    }
    pub fn clock(&self, local: Frame) -> Result<Frame, Error> {
        if self.length.0 <= 0 || self.offset.0 < 0 {
            return Err(invalid("invalid effect clock"));
        }
        let time = i128::from(self.offset.0) + i128::from(local.0);
        Ok(Frame(time.clamp(0, i128::from(self.length.0)) as i64))
    }
    /// Sample a scalar using this clip's preserved effect clock.
    pub fn sample(&self, property: Property, local: Frame) -> Result<i32, Error> {
        self.scalar(property).sample(self.clock(local)?)
    }
    /// Fade envelope in ppm, using the original window after trims/splits.
    pub fn fade_ppm(&self, local: Frame) -> Result<i32, Error> {
        let t = self.clock(local)?.0;
        if self.fade_in.0 < 0
            || self.fade_out.0 < 0
            || i128::from(self.fade_in.0) + i128::from(self.fade_out.0) > i128::from(self.length.0)
        {
            return Err(invalid("invalid fades"));
        }
        let mut value = 1_000_000i128;
        if self.fade_in.0 > 0 {
            value = value.min(i128::from(t) * 1_000_000 / i128::from(self.fade_in.0));
        }
        if self.fade_out.0 > 0 {
            value =
                value.min(i128::from(self.length.0 - t) * 1_000_000 / i128::from(self.fade_out.0));
        }
        Ok(value as i32)
    }
}
