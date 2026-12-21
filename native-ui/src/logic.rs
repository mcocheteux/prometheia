use rquickjs::{Context, Function, Runtime};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::RefCell;

struct Engine {
    context: Context,
    _runtime: Runtime,
}
thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

fn initialize() -> Result<Engine, String> {
    let runtime = Runtime::new().map_err(|error| error.to_string())?;
    runtime.set_memory_limit(96 * 1024 * 1024);
    runtime.set_max_stack_size(4 * 1024 * 1024);
    let context = Context::full(&runtime).map_err(|error| error.to_string())?;
    context.with(|ctx| {
        ctx.eval::<(), _>(include_str!("../js/runtime.js"))
            .map_err(|error| error.to_string())?;
        ctx.eval::<(), _>(include_str!("../assets/logic.js"))
            .map_err(|error| format!("{error}: {:?}", ctx.catch()))
    })?;
    Ok(Engine {
        context,
        _runtime: runtime,
    })
}

pub fn call<T: serde::de::DeserializeOwned>(operation: &str, data: Value) -> Result<T, String> {
    ENGINE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(initialize()?);
        }
        let engine = slot.as_ref().unwrap();
        let data = serde_json::to_string(&data).map_err(|error| error.to_string())?;
        let result = engine.context.with(|ctx| {
            let function: Function = ctx
                .globals()
                .get("prometheiaNative")
                .map_err(|error| error.to_string())?;
            function
                .call::<_, String>((operation, data))
                .map_err(|error| format!("{error}: {:?}", ctx.catch()))
        })?;
        serde_json::from_str(&result).map_err(|error| error.to_string())
    })
}

#[derive(Deserialize)]
pub struct Citation {
    pub plain: String,
    pub inline: String,
}
pub fn citation(item: &prometheia_library::Reference, style: &str) -> Result<Citation, String> {
    call("citation", json!({"item":item,"style":style}))
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub keeper: String,
    pub title: String,
    pub copies: Vec<String>,
    pub reason: String,
}
#[derive(Deserialize, Clone, PartialEq, Eq)]
pub struct DuplicatePair {
    pub left: String,
    pub right: String,
    pub reason: String,
}
#[derive(Deserialize, Clone, PartialEq, Eq)]
pub struct DuplicateResolution {
    pub review: usize,
    pub groups: Vec<DuplicateGroup>,
    pub pairs: Vec<DuplicatePair>,
}
pub fn duplicates(library: &prometheia_library::Library) -> Result<DuplicateResolution, String> {
    let snapshot = library.snapshot().map_err(|e| e.to_string())?;
    let research = library.research().map_err(|e| e.to_string())?;
    call(
        "duplicates",
        json!({"items":snapshot.references,"aliases":research.merged}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_project_report_has_scoped_links_and_citations() {
        let item = json!({"id":"paper","kind":"journalArticle","title":"Study","authors":["Jane Doe"],"creators":[],"attachments":[{"id":"pdf"}],"fields":{"DOI":"10.1000/a","date":"2026"},"collections":[],"annotations":[],"notes":[],"tags":[]});
        let report:Value=call("project-export",json!({"title":"Project","content":{"clips":[[1,{"attachment":"pdf","page":2,"rects":[[1,2,3,4]],"text":"Evidence","image":""}]],"evidence":[[2,{"attachment":"pdf","page":2,"method":"Test","sample":"20","finding":"Result","limitation":"None"}]]},"references":[item],"folderSources":[],"aliases":{},"keys":{"paper":"doe2026"},"libraryId":"test-library","publicationUrls":{}})).unwrap();
        let markdown = report["markdown"].as_str().unwrap();
        assert!(markdown.contains("library=test-library"));
        assert!(markdown.contains("rects="));
        assert!(markdown.contains("## Evidence table"));
        assert!(markdown.contains("doe2026"));
        assert!(report["bibliography"].as_str().unwrap().contains("doe2026"));
    }

    #[test]
    fn native_bundle_formats_citations_and_resolves_duplicates() {
        let item = json!({"id":"ref123","kind":"journalArticle","title":"A study","authors":["Jane Doe"],"creators":[],"fields":{"date":"2026","publicationTitle":"Journal","DOI":"10.1000/a"},"attachments":[],"annotations":[],"notes":[],"collections":[],"tags":[],"starred":false});
        let citation: Citation = call("citation", json!({"item":item,"style":"apa"})).unwrap();
        assert!(citation.plain.contains("Doe"));
        assert!(citation.plain.contains("2026"));
        let bib: String = call("bibliography", json!({"items":[item]})).unwrap();
        assert!(bib.contains("10.1000/a"));
        let mut copy = item.clone();
        copy["id"] = json!("ref456");
        let duplicates: DuplicateResolution =
            call("duplicates", json!({"items":[item,copy],"aliases":{}})).unwrap();
        assert_eq!(duplicates.groups.len(), 1);
    }
}
