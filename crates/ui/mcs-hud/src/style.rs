//! How the horizon and the angle-of-attack gauge look (src/panels/hud/horizonStyle.ts,
//! aoaZones.ts).

use mcs_ui::tr;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use egui::{Color32, ColorImage, Context, Id, TextureHandle, TextureOptions};
use image::ImageFormat;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use mcs_platform as platform;
use mcs_platform::settings::Key;
use mcs_ui::theme;

// --- Angle of attack gauge ---

pub const ZONES: Key<Zones> = Key::new("hud.aoaZones.v1", Zones::default);

/// The angles (degrees) where each color starts; blue is below green.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct Zones {
    pub green: f64,
    pub yellow: f64,
    pub red: f64,
}

impl Default for Zones {
    /// Mission Planner's.
    fn default() -> Self {
        Self {
            green: 0.0,
            yellow: 15.6,
            red: 25.0,
        }
    }
}

impl From<Value> for Zones {
    fn from(v: Value) -> Self {
        let d = Self::default();
        let of = |key: &str, or: f64| v.get(key).and_then(Value::as_f64).unwrap_or(or);
        let z = Self {
            green: of("green", d.green),
            yellow: of("yellow", d.yellow),
            red: of("red", d.red),
        };
        if z.go_up() { z } else { d }
    }
}

impl Zones {
    pub fn go_up(&self) -> bool {
        self.green < self.yellow && self.yellow < self.red
    }

    /// Where an angle is on the gauge, 0 at its bottom to 1 at its top. It shows an eighth of
    /// green to red more at both ends.
    pub fn share(&self, angle: f64) -> f32 {
        let margin = (self.red - self.green) / 8.0;
        ((angle - self.green + margin) / (self.red - self.green + 2.0 * margin)).clamp(0.0, 1.0) as f32
    }
}

// --- Horizon ---

pub const HORIZON: Key<Horizon> = Key::new("hud.horizon.v1", Horizon::default);

/// A picture as a data URL ("data:image/png;base64,…"). Cheap to clone: it is read every frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture(Arc<str>);

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(|s| Self(s.into()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "Value")]
pub struct Horizon {
    #[serde(serialize_with = "as_hex")]
    pub sky_top: Color32,
    #[serde(serialize_with = "as_hex")]
    pub sky_bottom: Color32,
    #[serde(serialize_with = "as_hex")]
    pub ground_top: Color32,
    #[serde(serialize_with = "as_hex")]
    pub ground_bottom: Color32,
    #[serde(serialize_with = "as_hex")]
    pub horizon_line: Color32,
    pub show_horizon_line: bool,
    /// Instead of the colors: its middle is the horizon.
    pub image: Option<Picture>,
}

fn as_hex<S: Serializer>(c: &Color32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&theme::to_hex(*c))
}

impl Default for Horizon {
    fn default() -> Self {
        Value::Null.into()
    }
}

impl From<Value> for Horizon {
    fn from(v: Value) -> Self {
        let color = |key: &str, or: [u8; 3]| {
            let saved = v.get(key).and_then(Value::as_str).and_then(theme::from_hex);
            saved.unwrap_or(Color32::from_rgb(or[0], or[1], or[2]))
        };
        Self {
            sky_top: color("skyTop", [0x0f, 0x4f, 0xa8]),
            sky_bottom: color("skyBottom", [0x5a, 0xa0, 0xf0]),
            ground_top: color("groundTop", [0x9a, 0x6a, 0x33]),
            ground_bottom: color("groundBottom", [0x4a, 0x30, 0x14]),
            horizon_line: color("horizonLine", [0xff; 3]),
            show_horizon_line: v.get("showHorizonLine").and_then(Value::as_bool).unwrap_or(true),
            image: v.get("image").and_then(Value::as_str).map(|s| Picture(s.into())),
        }
    }
}

impl Horizon {
    /// The default colors with this one's image.
    pub fn plain(&self) -> Self {
        Self {
            image: self.image.clone(),
            ..Self::default()
        }
    }
}

/// The longest side kept, and the longest data URL (about 2.2 MB of image).
const MOST_PX: u32 = 2048;
const MOST_CHARS: usize = 3_000_000;

impl Picture {
    /// From a .png or .jpg file's bytes, made smaller until it is fit for the settings file.
    pub fn from_file(bytes: &[u8]) -> Result<Self, String> {
        let format = image::guess_format(bytes).ok();
        let Some(format @ (ImageFormat::Png | ImageFormat::Jpeg)) = format else {
            return Err(tr!("Please choose a .png or .jpg image").into());
        };
        let png = format == ImageFormat::Png;
        let mut img = decode(bytes)?;
        if img.width().max(img.height()) > MOST_PX {
            img = img.thumbnail(MOST_PX, MOST_PX);
        }
        loop {
            let mut out = std::io::Cursor::new(Vec::new());
            // JPEG has no transparency.
            let written = if png {
                img.write_to(&mut out, format)
            } else {
                img.to_rgb8().write_to(&mut out, format)
            };
            written.map_err(|e| e.to_string())?;
            let kind = if png { "png" } else { "jpeg" };
            let url = format!("data:image/{kind};base64,{}", STANDARD.encode(out.into_inner()));
            if url.len() <= MOST_CHARS || img.width() <= 256 {
                return Ok(Self(url.into()));
            }
            img = img.thumbnail(img.width() * 3 / 4, img.height() * 3 / 4);
        }
    }

    fn pixels(&self) -> Result<ColorImage, String> {
        let data = self.0.split_once(";base64,").ok_or("not an image")?.1;
        let img = decode(&STANDARD.decode(data).map_err(|e| e.to_string())?)?;
        let img = if img.width().max(img.height()) > MOST_PX {
            img.thumbnail(MOST_PX, MOST_PX)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
    }

    /// As a texture, once it is decoded (on another thread); None until then, or when it can't be.
    pub fn texture(&self, ctx: &Context) -> Option<TextureHandle> {
        let id = Id::unique("horizon image");
        let held: Option<Held> = ctx.data(|d| d.get_temp(id));
        if let Some((of, texture)) = held
            && (Arc::ptr_eq(&of.0, &self.0) || of == *self)
        {
            return texture;
        }
        ctx.data_mut(|d| d.insert_temp::<Held>(id, (self.clone(), None)));
        let (me, ctx) = (self.clone(), ctx.clone());
        let work = move || match me.pixels() {
            Ok(img) => {
                let t = ctx.load_texture("horizon", img, TextureOptions::LINEAR);
                ctx.data_mut(|d| {
                    // Unless another one was chosen meanwhile.
                    if d.get_temp::<Held>(id).is_some_and(|h| h.0 == me) {
                        d.insert_temp::<Held>(id, (me, Some(t)));
                    }
                });
                ctx.request_repaint();
            }
            Err(e) => log::warn!("the horizon's image can't be shown: {e}"),
        };
        if let Err(e) = platform::spawn("horizon image", work) {
            log::error!("the horizon's image thread could not start: {e}");
        }
        None
    }
}

type Held = (Picture, Option<TextureHandle>);

fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(20_000), Some(20_000));
    reader.limits(limits);
    reader.decode().map_err(|_| tr!("That file isn't a readable image").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_must_go_up() {
        let read = |s| serde_json::from_str::<Zones>(s).unwrap();
        assert_eq!(read(r#"{"yellow":12}"#).yellow, 12.0);
        assert_eq!(read(r#"{"yellow":30}"#), Zones::default());
        let z = Zones::default();
        assert_eq!([z.share(-9.0), z.share(40.0)], [0.0, 1.0]);
        assert!((z.share(z.green) - 0.1).abs() < 1e-6 && (z.share(z.red) - 0.9).abs() < 1e-6);
    }

    #[test]
    fn an_image_is_kept_small_and_comes_back() {
        let img = image::RgbaImage::from_fn(2100, 300, |x, _| image::Rgba([(x % 256) as u8, 0, 0, 128]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        let p = Picture::from_file(png.get_ref()).unwrap();
        let h = Horizon {
            image: Some(p.clone()),
            sky_top: Color32::RED,
            ..Default::default()
        };
        let again: Horizon = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(again, h);
        let shown = p.pixels().unwrap();
        assert!(
            shown.resolution()[0] == 2048 && (120..=136).contains(&shown.pixels()[0].a()),
            "it keeps its transparency"
        );
        assert_eq!(Picture::from_file(b"GIF89a"), Err("Please choose a .png or .jpg image".into()));
        assert!(Picture::from_file(&png.get_ref()[..200]).is_err(), "cut short");
        let mut jpg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(40, 30).write_to(&mut jpg, ImageFormat::Jpeg).unwrap();
        assert!(Picture::from_file(jpg.get_ref()).unwrap().0.starts_with("data:image/jpeg;base64,"));
        assert!(Picture("data:image/png;base64,AAAA".into()).pixels().is_err());
        assert_eq!(
            h.plain(),
            Horizon {
                image: Some(p),
                ..Default::default()
            }
        );
    }
}
