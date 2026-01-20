use gst::glib;
use gst::prelude::*;
use gst::subclass::prelude::*;
use std::sync::{LazyLock, Mutex};
use zstd::stream::raw::Operation;

// Magic numbers for format detection
const ZSTD_MAGIC: u32 = 0xFD2FB528;
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const BZIP_MAGIC: [u8; 3] = [b'B', b'Z', b'h'];

// Output buffer size for decompression (64KB)
const OUTPUT_BUFFER_SIZE: usize = 64 * 1024;

pub enum DecompressorState {
    Detecting,
    Gzip(flate2::Decompress),
    Bzip(bzip2::Decompress),
    Zstd(zstd::stream::raw::Decoder<'static>),
}

pub struct Multidec {
    srcpad: gst::Pad,
    sinkpad: gst::Pad,
    state: Mutex<DecompressorState>,
}

impl Multidec {
    fn reset(&self) {
        let mut state = self.state.lock().unwrap();
        *state = DecompressorState::Detecting;
    }

    fn sink_chain(
        &self,
        _pad: &gst::Pad,
        buffer: gst::Buffer,
    ) -> Result<gst::FlowSuccess, gst::FlowError> {
        let state = self.state.lock().unwrap();
        if matches!(*state, DecompressorState::Detecting) {
            drop(state);
            if !self.detect_and_init(&buffer) {
                return Err(gst::FlowError::NotNegotiated);
            }
        } else {
            drop(state);
        }
        self.decompress(&buffer)
    }

    fn sink_event(&self, pad: &gst::Pad, event: gst::Event) -> bool {
        match event.view() {
            gst::EventView::Caps(caps) => {
                let caps = caps.caps();

                let mut state = self.state.lock().unwrap();

                if let Some(s) = caps.structure(0) {
                    let name = s.name().as_str();
                    match name {
                        "application/x-zstd" => self.init_zstd(&mut state),
                        "application/x-gzip" => self.init_gzip(&mut state),
                        "application/x-bzip" => self.init_bzip(&mut state),
                        _ => {
                            gst::warning!(CAT, imp = self, "Unsupported caps: {}", name);
                            false
                        }
                    }
                } else {
                    gst::warning!(CAT, imp = self, "Empty caps received");
                    false
                }
            }
            _ => gst::Pad::event_default(pad, Some(&*self.obj()), event),
        }
    }

    fn init_zstd(&self, state: &mut DecompressorState) -> bool {
        match zstd::stream::raw::Decoder::new() {
            Ok(decoder) => {
                *state = DecompressorState::Zstd(decoder);
                true
            }
            Err(e) => {
                gst::error!(CAT, imp = self, "Failed to create zstd decoder: {}", e);
                false
            }
        }
    }

    fn init_gzip(&self, state: &mut DecompressorState) -> bool {
        let decoder = flate2::Decompress::new_gzip(15);
        *state = DecompressorState::Gzip(decoder);
        true
    }

    fn init_bzip(&self, state: &mut DecompressorState) -> bool {
        let decoder = bzip2::Decompress::new(false);
        *state = DecompressorState::Bzip(decoder);
        true
    }

    fn detect_and_init(&self, buffer: &gst::Buffer) -> bool {
        let in_map = match buffer.map_readable() {
            Ok(map) => map,
            Err(_) => {
                gst::error!(CAT, imp = self, "Failed to map buffer for format detection");
                return false;
            }
        };

        let len = in_map.len();
        let data = in_map.as_slice();
        let mut state = self.state.lock().unwrap();

        if len >= 4 && u32::from_le_bytes(data[0..4].try_into().unwrap()) == ZSTD_MAGIC {
            gst::debug!(CAT, imp = self, "Detected zstd format");
            self.init_zstd(&mut state)
        } else if len >= 2 && data[0..2] == GZIP_MAGIC {
            gst::debug!(CAT, imp = self, "Detected gzip format");
            self.init_gzip(&mut state)
        } else if len >= 3 && data[0..3] == BZIP_MAGIC {
            gst::debug!(CAT, imp = self, "Detected bzip2 format");
            self.init_bzip(&mut state)
        } else {
            gst::error!(CAT, imp = self, "Unknown compression format");
            false
        }
    }

    fn decompress(&self, buffer: &gst::Buffer) -> Result<gst::FlowSuccess, gst::FlowError> {
        let mut state = self.state.lock().unwrap();
        match &mut *state {
            DecompressorState::Zstd(decoder) => self.decompress_loop(buffer, |input, output| {
                let status = decoder
                    .run_on_buffers(input, output)
                    .map_err(|e| format!("zstd decompression error: {e}"))?;
                Ok((status.bytes_read, status.bytes_written, false))
            }),
            DecompressorState::Gzip(decoder) => self.decompress_loop(buffer, |input, output| {
                let in_before = decoder.total_in();
                let out_before = decoder.total_out();
                let status = decoder
                    .decompress(input, output, flate2::FlushDecompress::None)
                    .map_err(|e| format!("gzip decompression error: {e}"))?;
                let bytes_read = (decoder.total_in() - in_before) as usize;
                let bytes_written = (decoder.total_out() - out_before) as usize;
                let is_eos = status == flate2::Status::StreamEnd;
                Ok((bytes_read, bytes_written, is_eos))
            }),
            DecompressorState::Bzip(decoder) => self.decompress_loop(buffer, |input, output| {
                let in_before = decoder.total_in();
                let out_before = decoder.total_out();
                let status = decoder
                    .decompress(input, output)
                    .map_err(|e| format!("bzip2 decompression error: {e}"))?;
                let bytes_read = (decoder.total_in() - in_before) as usize;
                let bytes_written = (decoder.total_out() - out_before) as usize;
                let is_eos = status == bzip2::Status::StreamEnd;
                Ok((bytes_read, bytes_written, is_eos))
            }),
            DecompressorState::Detecting => {
                gst::error!(CAT, imp = self, "Decompressor not initialized");
                Err(gst::FlowError::NotNegotiated)
            }
        }
    }

    /// Unified decompression loop that handles buffer allocation, pushing, and error handling.
    /// The closure should return (bytes_read, bytes_written, is_end_of_stream).
    fn decompress_loop<F>(
        &self,
        buffer: &gst::Buffer,
        mut decode_fn: F,
    ) -> Result<gst::FlowSuccess, gst::FlowError>
    where
        F: FnMut(&[u8], &mut [u8]) -> Result<(usize, usize, bool), String>,
    {
        let in_map = buffer.map_readable().map_err(|_| {
            gst::error!(CAT, imp = self, "Failed to map input buffer");
            gst::FlowError::Error
        })?;
        let mut input = in_map.as_slice();

        while !input.is_empty() {
            let mut out_buffer = gst::Buffer::with_size(OUTPUT_BUFFER_SIZE).map_err(|_| {
                gst::error!(CAT, imp = self, "Failed to allocate output buffer");
                gst::FlowError::Error
            })?;

            let (bytes_read, bytes_written, is_eos) = {
                let mut out_map = out_buffer.make_mut().map_writable().map_err(|_| {
                    gst::error!(CAT, imp = self, "Failed to map output buffer");
                    gst::FlowError::Error
                })?;

                decode_fn(input, out_map.as_mut_slice()).map_err(|e| {
                    gst::error!(CAT, imp = self, "{}", e);
                    gst::FlowError::Error
                })?
            };

            // Safety check: prevent infinite loop if decoder makes no progress
            if bytes_read == 0 && bytes_written == 0 && !is_eos {
                gst::warning!(CAT, imp = self, "Decoder made no progress, breaking loop");
                break;
            }

            out_buffer.make_mut().set_size(bytes_written);
            if out_buffer.size() > 0 {
                self.srcpad.push(out_buffer)?;
            }

            if is_eos {
                break;
            }
            input = &input[bytes_read..];
        }

        Ok(gst::FlowSuccess::Ok)
    }
}

#[glib::object_subclass]
impl ObjectSubclass for Multidec {
    const NAME: &'static str = "GstRsMultidec";
    type Type = super::Multidec;
    type ParentType = gst::Element;

    fn with_class(klass: &Self::Class) -> Self {
        let templ = klass.pad_template("sink").unwrap();
        let sinkpad = gst::Pad::builder_from_template(&templ)
            .chain_function(|pad, parent, buffer| {
                Multidec::catch_panic_pad_function(
                    parent,
                    || Err(gst::FlowError::Error),
                    |multidec| multidec.sink_chain(pad, buffer),
                )
            })
            .event_function(|pad, parent, event| {
                Multidec::catch_panic_pad_function(
                    parent,
                    || false,
                    |multidec| multidec.sink_event(pad, event),
                )
            })
            .build();

        let templ = klass.pad_template("src").unwrap();
        let srcpad = gst::Pad::from_template(&templ);

        Self {
            srcpad,
            sinkpad,
            state: Mutex::new(DecompressorState::Detecting),
        }
    }
}

impl GstObjectImpl for Multidec {}

impl ObjectImpl for Multidec {
    fn constructed(&self) {
        self.parent_constructed();
        let obj = self.obj();

        obj.add_pad(&self.sinkpad).unwrap();
        obj.add_pad(&self.srcpad).unwrap();
    }
}

impl ElementImpl for Multidec {
    fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
        static ELEMENT_METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
            gst::subclass::ElementMetadata::new(
                "Universal Decompressor",
                "Generic",
                "Decodes zstd, gzip and bzip2 compressed data",
                "Lluc Simó Margalef <lluc.simo@protonmail.com>",
            )
        });

        Some(&*ELEMENT_METADATA)
    }

    fn pad_templates() -> &'static [gst::PadTemplate] {
        static PAD_TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
            let caps = gst::Caps::new_any();
            let src_pad_template = gst::PadTemplate::new(
                "src",
                gst::PadDirection::Src,
                gst::PadPresence::Always,
                &caps,
            )
            .unwrap();

            let caps = gst::Caps::builder_full()
                .structure(gst::Structure::builder("application/x-zstd").build())
                .structure(gst::Structure::builder("application/x-gzip").build())
                .structure(gst::Structure::builder("application/x-bzip").build())
                .build();
            let sink_pad_template = gst::PadTemplate::new(
                "sink",
                gst::PadDirection::Sink,
                gst::PadPresence::Always,
                &caps,
            )
            .unwrap();

            vec![src_pad_template, sink_pad_template]
        });

        PAD_TEMPLATES.as_ref()
    }

    fn change_state(
        &self,
        transition: gst::StateChange,
    ) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
        self.parent_change_state(transition)?;

        if transition == gst::StateChange::ReadyToNull {
            self.reset()
        }

        Ok(gst::StateChangeSuccess::Success)
    }
}

static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
    gst::DebugCategory::new(
        "rsmultidec",
        gst::DebugColorFlags::empty(),
        Some("Rust multi decompressor"),
    )
});
