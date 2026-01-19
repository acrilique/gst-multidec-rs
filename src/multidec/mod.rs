use gst::glib;
use gst::prelude::*;

mod imp;

glib::wrapper! {
    pub struct Multidec(ObjectSubclass<imp::Multidec>) @extends gst::Element, gst::Object;
}

pub fn register(plugin: &gst::Plugin) -> Result<(), glib::BoolError> {
    gst::Element::register(
        Some(plugin),
        "rsmultidec",
        gst::Rank::NONE,
        Multidec::static_type(),
    )
}
