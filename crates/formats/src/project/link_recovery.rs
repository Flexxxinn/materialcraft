//! Recover graph references by identifier within a known source package.
use materialcraft_core::{Graph, GraphInstance, Package};
use std::collections::BTreeMap;

fn instances(package: &Package) -> impl Iterator<Item = (&GraphInstance, bool)> {
    package.graphs.iter().flat_map(|graph| {
        let material = graph.nodes.iter().filter_map(|node| node.instance.as_ref()).map(|instance| (instance, false));
        let functions = graph.functions().flat_map(|function| &function.nodes).filter_map(|node| node.instance.as_ref()).map(|instance| (instance, true));
        material.chain(functions)
    })
}

fn matching_graph<'a>(source: &'a Package, requested: &str, function: bool) -> Option<&'a Graph> {
    let (folder, name) = requested.rsplit_once('/').unwrap_or(("", requested));
    let mut matches = source.graphs.iter().filter(|graph| graph.name == name);
    let first = matches.next()?;
    let matched = if first.folder == folder {
        first
    } else if let Some(second) = matches.next() {
        // A saved full path wins even when another folder contains the same identifier
        std::iter::once(second).chain(matches).find(|graph| graph.folder == folder)?
    } else {
        first
    };

    (matched.function.is_some() == function).then_some(matched)
}

/// A substitute package must account for every instance that referred to the missing file.
pub fn accepts(caller: &Package, missing: &str, source: &Package) -> bool {
    let mut required = instances(caller).filter(|(instance, _)| instance.package == missing).peekable();
    required.peek().is_some() && required.all(|(instance, function)| matching_graph(source, &instance.graph, function).is_some())
}

/// Return a corrected caller only if a package or graph moved. The lookup stays in the caller's namespace.
pub fn reconnect<'a>(
    caller: &Package,
    moved: &BTreeMap<String, String>,
    lookup: impl Fn(&str) -> Option<&'a Package>,
    warnings: &mut Vec<String>,
) -> Option<Package> {
    // Inspect borrowed instances first so unchanged snapshots keep sharing all graph storage
    let mut graphs = BTreeMap::<String, BTreeMap<String, String>>::new();
    let mut checked = std::collections::BTreeSet::new();
    for (instance, function) in instances(caller) {
        let file = moved.get(&instance.package).unwrap_or(&instance.package);
        let Some(source) = lookup(file) else { continue };
        if !checked.insert((&instance.package, &instance.graph, function)) {
            continue;
        }

        let Some(graph) = matching_graph(source, &instance.graph, function) else {
            warnings.push(format!("Could not resolve graph `{}` in `{file}`. The instance is disconnected.", instance.graph));
            continue;
        };

        if instance.graph.rsplit_once('/').is_some_and(|(folder, _)| folder != graph.folder) {
            graphs.entry(instance.package.clone()).or_default().insert(instance.graph.clone(), graph.sbs_path());
        }
    }

    if graphs.is_empty() && moved.is_empty() {
        return None;
    }

    let mut repaired = caller.clone();
    if !graphs.is_empty() {
        for graph in &mut repaired.graphs {
            if graph.instances().any(|instance| graphs.contains_key(&instance.package)) {
                for instance in graph.instances_mut() {
                    if let Some(path) = graphs.get(&instance.package).and_then(|names| names.get(&instance.graph)) {
                        instance.graph.clone_from(path);
                    }
                }
            }
        }
    }
    super::remap(&mut repaired, moved, "");
    Some(repaired)
}
