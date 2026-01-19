use gst::glib;
use gst::prelude::*;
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
}
