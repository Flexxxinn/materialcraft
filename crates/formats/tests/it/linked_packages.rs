//! In-memory projects authored here to exercise the archive reader and writer together.
use materialcraft_core::{Graph, GraphInstance, Package, ResourceBytes};
use materialcraft_formats::{
    project::{self, ProjectFiles},
    sbs,
};
use std::collections::BTreeMap;

fn project_with_link(requested: &str, members: &[(&str, &str)]) -> ProjectFiles {
    let mut caller = Package::new("Caller");
    let mut graph = Graph::new("Target");
    let node = graph.add_node("graph_instance", [0.; 2]);
    graph.node_mut(node).unwrap().instance = Some(GraphInstance {
        package: "old/material.sbs".into(),
        graph: requested.into(),
        label: String::new(),
        inputs: vec![],
        outputs: vec![],
        defaults: Default::default(),
    });
    caller.graphs.push(graph);
    let entry = project::SBS_ENTRY.to_owned();
    let mut files = BTreeMap::from([(entry.clone(), ResourceBytes::new(sbs::write_sbs(&caller).unwrap()))]);
    for &(file, name) in members {
        let mut source = Package::new("Source");
        let mut graph = Graph::new(name);
        graph.folder = "Moved".into();
        source.graphs.push(graph);
        files.insert(file.into(), ResourceBytes::new(sbs::write_sbs(&source).unwrap()));
    }
    ProjectFiles { entry, files }
}

#[test]
fn archived_package_and_graph_moves_survive_repacking() {
    let files = project_with_link("Old/Material", &[("new/material.sbs", "Material")]);
    let opened = project::read(&files.zip().unwrap(), "caller.mcraft").unwrap();
    let instance = opened.pkg.graphs[0].instances().next().unwrap();

    assert_eq!(instance.package, format!("{}new/material.sbs", project::dependency_prefix("caller.mcraft")));

    let saved = ProjectFiles::build(&opened.pkg, "copy.mcraft", true).unwrap();
    let copy = project::read(&saved.zip().unwrap(), "copy.mcraft").unwrap();
    for read in [opened, copy] {
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);

        let instance = read.pkg.graphs[0].instances().next().unwrap();
        assert_eq!(instance.graph, "Moved/Material");
        assert!(read.pkg.dependencies[&instance.package].graph_by_name(&instance.graph).is_some());
    }
}

#[test]
fn archived_root_to_folder_move_preserves_the_recovered_graph_identity() {
    let files = project_with_link("Material", &[("new/material.sbs", "Material")]);
    let opened = project::read(&files.zip().unwrap(), "caller.mcraft").unwrap();
    let saved = ProjectFiles::build(&opened.pkg, "copy.mcraft", true).unwrap();
    let mut copy = project::read(&saved.zip().unwrap(), "copy.mcraft").unwrap();
    let instance = copy.pkg.graphs[0].instances().next().unwrap();
    std::sync::Arc::make_mut(copy.pkg.dependencies.get_mut(&instance.package).unwrap()).graphs.push(Graph::new("Material"));

    assert!(copy.warnings.is_empty(), "{:?}", copy.warnings);
    assert_eq!(instance.graph, "Moved/Material");
    assert_eq!(copy.pkg.dependencies[&instance.package].graph_by_name(&instance.graph).unwrap().1.folder, "Moved");
}

#[test]
fn missing_ambiguous_or_incompatible_archived_packages_keep_the_reference_without_reading_disk() {
    for files in [
        project_with_link("Old/Material", &[]),
        project_with_link("Old/Material", &[("a/material.sbs", "Material"), ("b/material.sbs", "Material")]),
        project_with_link("Old/Material", &[("new/material.sbs", "Different")]),
    ] {
        let read = project::read_files(&files, "caller.mcraft", None, &|_| panic!("unexpected external read")).unwrap();
        let instance = read.pkg.graphs[0].instances().next().unwrap();

        assert_eq!(instance.package, format!("{}old/material.sbs", project::dependency_prefix("caller.mcraft")));
        assert_eq!(instance.graph, "Old/Material");
        assert!(!read.pkg.dependencies.contains_key(&instance.package));
        assert!(read.warnings.iter().any(|warning| warning.contains("old/material.sbs")), "{:?}", read.warnings);
    }
}

#[test]
fn local_graph_move_in_the_archive_root_reconnects_only_a_unique_name() {
    let mut caller = Package::new("Caller");
    let mut graph = Graph::new("Caller");
    let node = graph.add_node("graph_instance", [0.; 2]);
    graph.node_mut(node).unwrap().instance = Some(GraphInstance {
        package: String::new(),
        graph: "Old/Material".into(),
        label: String::new(),
        inputs: vec![],
        outputs: vec![],
        defaults: Default::default(),
    });
    caller.graphs.push(graph);
    for folder in ["New", "Other"] {
        let mut source = Graph::new("Material");
        source.folder = folder.into();
        caller.graphs.push(source);
        let files = ProjectFiles::build(&caller, "local.mcraft", true).unwrap();
        let opened = project::read(&files.zip().unwrap(), "local.mcraft").unwrap();
        let graph = opened.pkg.graph_by_name("Caller").unwrap().1;
        if folder == "New" {
            assert!(opened.warnings.is_empty(), "{:?}", opened.warnings);
            assert_eq!(graph.instances().next().unwrap().graph, "New/Material");
        } else {
            assert!(!opened.warnings.is_empty());
            assert!(graph.instances().next().is_none());
        }
    }
}
