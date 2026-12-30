use super::*;
use device::Capture;
use std::thread::JoinHandle;

#[test]
fn local_photo_decodes_one_serial_without_a_network() {
    let bars = barcoders::sym::code128::Code128::new("ƁUSB-001")
        .unwrap()
        .encode();
    let img = image::GrayImage::from_fn((bars.len() as u32 + 24) * 3, 180, |x, _| {
        let black = bars.get((x / 3).wrapping_sub(12) as usize) == Some(&1);
        image::Luma([if black { 0 } else { 255 }])
    });
    let mut buf = std::io::Cursor::new(vec![]);
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    assert_eq!(decode(buf.get_ref()).unwrap(), "USB-001");
    assert!(decode(b"broken").is_err());
}

fn decode(bytes: &[u8]) -> Capture<String> {
    const BAD: &str = "Choose a PNG or JPEG up to 16 MB and 6000 pixels per side.";
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(BAD);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| BAD)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(6000);
    limits.max_image_height = Some(6000);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| BAD)?.into_luma8();
    let (w, h) = img.dimensions();
    let code = rxing::helpers::detect_in_luma(img.into_raw(), w, h, None)
        .map_err(|_| "No barcode found. Try again or enter manually.")?;
    Ok(code.getText().to_string())
}

pub(super) struct Pending(JoinHandle<Capture<String>>, bool);

impl Startup {
    pub(super) fn begin_capture(&mut self, camera: bool, tx: &mut Tx) {
        let b = &mut self.shell.bill;
        if b.capture.is_some() || b.pairing.is_some() {
            return;
        }
        // Scripted recognition still goes through the same item and serial validation.
        if camera && !b.sale.model_scan && self.shell.current.slug == "invoices"
            && let Some(result) = super::super::super::replay_outcome("camera")
        {
            match result.as_str() {
                "accepted" => {
                    if self.accept_scans(vec!["USB-001".into()], tx) {
                        self.effect(1, "serial", tx);
                    }
                }
                "cancelled" => b.message = "Selection cancelled. Serial entry unchanged.".into(),
                _ => b.message = "Camera unavailable or access denied.".into(),
            }
            return;
        }
        b.capture = Some(Pending(std::thread::spawn(move || {
            let bytes = if camera {
                device::camera()
            } else {
                device::photo()
            }?;
            decode(&bytes)
        }), camera));
        tx.focus_when_shown("cancel-scan", true);
        tx.wake_at(tx.clock() + 0.1);
    }

    pub(in crate::desktop::startup::shell) fn poll_capture(&mut self, tx: &mut Tx) -> bool {
        let b = &mut self.shell.bill;
        if let Some(pair) = &mut b.pairing {
            tx.wake_at(tx.clock() + 0.25);
            if pair.expired() {
                b.pairing = None;
                b.message = "Phone session expired. Pair again.".into();
                tx.focus_when_shown(
                    if self.shell.current.slug == "purchase-orders" {
                        "po-scan"
                    } else {
                        "bill-10"
                    },
                    true,
                );
            } else {
                pair.refresh();
            }
            return true;
        }
        let Some(pending) = &b.capture else {
            return false;
        };
        if !pending.0.is_finished() {
            tx.wake_at(tx.clock() + 0.1);
            return false;
        }
        let Some(pending) = b.capture.take() else {
            return false;
        };
        let model = std::mem::take(&mut b.sale.model_scan);
        match pending
            .0
            .join()
            .unwrap_or(Err("Capture failed. Enter manually."))
        {
            Ok(serial) if self.shell.current.slug == "purchase-orders" => {
                self.accept_order_code(&serial, tx);
            }
            Ok(serial) if model => {
                b.sale.model = TextEdit::new(&serial);
                tx.focus_when_shown("model", true);
            }
            Ok(serial) => {
                if self.accept_scans(vec![serial], tx) && pending.1 {
                    self.effect(1, "serial", tx);
                }
            }
            Err(message) => {
                b.message = message.into();
                tx.focus_when_shown(
                    if self.shell.current.slug == "purchase-orders" {
                        "po-scan"
                    } else {
                        "bill-10"
                    },
                    true,
                );
            }
        }
        true
    }

    pub(super) fn accept_scans(&mut self, serials: Vec<String>, tx: &mut Tx) -> bool {
        let b = &mut self.shell.bill;
        if serials.is_empty()
            || serials
                .iter()
                .any(|s| s.contains(',') || s.chars().any(char::is_control))
        {
            b.message = "Invalid serial. Enter one printed code at a time.".into();
            tx.focus_when_shown(
                if self.shell.current.slug == "purchase-orders" {
                    "po-scan"
                } else {
                    "bill-10"
                },
                true,
            );
            return false;
        }
        let previous = b.fields[10].text.to_string();
        let mut value = previous
            .trim_end()
            .strip_suffix(',')
            .unwrap_or(previous.trim_end())
            .to_string();
        if !value.is_empty() {
            value.push(',')
        }
        value.push_str(&serials.join(","));
        let Page::Open(session, i, ..) = &self.page else {
            return false;
        };
        let id = self.companies[*i].id;
        let product = match &b.created {
            Some(key) => session.catalog_item(id, key),
            None => session.exact_item(id, &b.fields[3].text),
        };
        let validated = product
            .map_err(|_| "Choose a product before scanning.")
            .and_then(|product| {
                let mut row = line(
                    &product,
                    &b.fields[4].text,
                    &b.fields[5].text,
                    &b.fields[6].text,
                )?;
                row.serials = value.split(',').map(|v| v.trim().to_string()).collect();
                row.validate_serials()
            });
        let accepted = validated.is_ok();
        match validated {
            Err(message) => b.message = message.into(),
            Ok(()) => {
                b.fields[10] = TextEdit::new(&value);
                b.message = "Serial captured. Review and add the line.".into();
            }
        }
        tx.focus_when_shown(
            if self.shell.current.slug == "purchase-orders" {
                "po-scan"
            } else {
                "bill-10"
            },
            true,
        );
        tx.scroll_center("bill-10");
        accepted
    }
}

pub(super) fn controls(el: El, p: &theme::Palette, width: f32) -> El {
    el.child(
        button(p, "photo-serial", "Choose serial photo", |s, tx| {
            s.begin_capture(false, tx)
        })
        .w(width),
    )
    .child(
        button(p, "camera-serial", "Capture serial with camera", |s, tx| {
            s.begin_capture(true, tx)
        })
        .w(width),
    )
    .child(
        button(
            p,
            "phone-serial",
            "Pair phone on Wi-Fi",
            Startup::pair_phone,
        )
        .w(width),
    )
}
