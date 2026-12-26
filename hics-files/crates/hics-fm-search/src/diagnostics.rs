//! Emit structured warnings to the host dispatcher without adding tracing's
//! blanket Instrument and WithSubscriber impls to the frozen SDK.
use tracing_core::{
    Event, Level, Metadata, callsite::DefaultCallsite, dispatcher, field, metadata,
};

static SITE: DefaultCallsite = DefaultCallsite::new(&META);
static META: Metadata<'static> = metadata! {
    name: "search warning",
    target: "hics_files",
    level: Level::WARN,
    fields: &["message", "component", "detail"],
    callsite: &SITE,
    kind: metadata::Kind::EVENT,
};

pub(crate) fn warn(component: &str, message: &str, error: &dyn std::fmt::Display) {
    dispatcher::get_default(|dispatch| {
        if dispatch.enabled(&META) {
            let detail = field::display(error);
            let values: [Option<&dyn field::Value>; 3] =
                [Some(&message), Some(&component), Some(&detail)];
            let fields = META.fields().value_set_all(&values);
            dispatch.event(&Event::new(&META, &fields));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscriber_receives_structured_search_warning() -> Result<(), Box<dyn std::error::Error>> {
        let sink = tempfile::tempfile()?;
        let mut reader = sink.try_clone()?;
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_writer(std::sync::Mutex::new(sink))
            .finish();
        dispatcher::with_default(&dispatcher::Dispatch::new(subscriber), || {
            warn("durable", "index unlock failed", &"fixture");
        });
        std::io::Seek::rewind(&mut reader)?;
        let line = std::io::read_to_string(reader)?;
        for token in
            ["WARN", "hics_files", "index unlock failed", "component=\"durable\"", "detail=fixture"]
        {
            assert!(line.contains(token), "{token} missing from {line}");
        }
        Ok(())
    }
}
