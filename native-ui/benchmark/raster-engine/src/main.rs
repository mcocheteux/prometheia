use hayro::{
    PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf, vello_cpu::color::palette::css::WHITE,
};
use pdfium_render::prelude::*;
use std::{hint::black_box, sync::Arc, time::Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let lib = args.next().expect("PDFium library path");
    let pdfium = Pdfium::new(Pdfium::bind_to_library(lib).unwrap());
    for path in args {
        let bytes = Arc::new(std::fs::read(&path).unwrap());
        let mut results = (Vec::new(), Vec::new());
        for trial in 0..10 {
            for engine in if trial % 2 == 0 { [0, 1] } else { [1, 0] } {
                let start = Instant::now();
                match engine {
                    0 => {
                        let pdf = pdfium
                            .load_pdf_from_byte_slice(bytes.as_slice(), None)
                            .unwrap();
                        let page = pdf.pages().get(0).unwrap();
                        let bitmap = page
                            .render_with_config(
                                &PdfRenderConfig::new()
                                    .set_target_width(780)
                                    .set_format(PdfBitmapFormat::BGRA),
                            )
                            .unwrap();
                        black_box(bitmap.as_raw_bytes());
                        results.0.push(start.elapsed().as_secs_f64() * 1000.);
                    }
                    _ => {
                        let pdf = Pdf::new(bytes.clone()).unwrap();
                        let page = &pdf.pages()[0];
                        let scale = 780. / page.render_dimensions().0;
                        let rendered = hayro::render(
                            page,
                            &RenderCache::new(),
                            &InterpreterSettings::default(),
                            &RenderSettings::default(),
                            &PixmapSettings {
                                x_scale: scale,
                                y_scale: scale,
                                bg_color: WHITE,
                            },
                        );
                        black_box(rendered);
                        results.1.push(start.elapsed().as_secs_f64() * 1000.);
                    }
                }
            }
        }
        println!("{path}: PDFium {:?}, Hayro {:?}", results.0, results.1);
    }
}
