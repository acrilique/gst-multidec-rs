use gst::glib;
use gst::subclass::prelude::*;
use std::sync::LazyLock;

#[derive(Debug, Default)]
pub struct Multidec {}

#[glib::object_subclass]
impl ObjectSubclass for Multidec {
    const NAME: &'static str = "GstRsMultidec";
    type Type = super::Multidec;
    type ParentType = gst::Element;
}

impl GstObjectImpl for Multidec {}

impl ObjectImpl for Multidec {}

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

            let caps = gst::Caps::builder_from_static(glib::gstr!(
                "application/x-zstd; application/x-gzip; application/x-bzip"
            ))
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
}

static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
    gst::DebugCategory::new(
        "rsmultidec",
        gst::DebugColorFlags::empty(),
        Some("Rust multi decompressor"),
    )
});
