use std::path::PathBuf;
use xray_formats::savegames::SaveObjectRecord;
use xray_formats::scop::ScopAlifeEntity;
use xray_formats::spawns::{M_UPDATE, INVALID_OBJECT_ID};
use xray_formats::vfs_bridge::load_all_spawn_from_vfs;
use xray_vfs::VirtualFileSystem;

#[test]
#[ignore]
fn probe_all_spawn() {
    let root = PathBuf::from(r"D:\Games\Anomaly");
    let vfs = VirtualFileSystem::mount_game_root(&root).expect("mount VFS");
    let archive = load_all_spawn_from_vfs(&vfs, "all.spawn").expect("parse all.spawn");
    println!("header={:?}", archive.header);
    println!("levels={:?}", archive
        .game_graph
        .header
        .levels
        .iter()
        .map(|l| (l.id, l.name.clone()))
        .collect::<Vec<_>>());
    println!("vertices={}", archive.game_graph.vertices.len());
    let lvl = archive
        .game_graph
        .header
        .levels
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case("l01_escape"));
    let level_id = lvl.map(|l| l.id).unwrap();
    println!("level_id={}", level_id);
    let mut sections_all = std::collections::BTreeMap::<String, usize>::new();
    let mut sections_on = std::collections::BTreeMap::<String, usize>::new();
    let mut parsed_ok = 0usize;
    let mut parsed_err = 0usize;
    let mut with_visual = 0usize;
    let mut no_gvid = 0usize;
    let mut bad_gvid = 0usize;
    let mut gvid_levels = std::collections::BTreeMap::<u8, usize>::new();
    let mut stalker_examples = Vec::new();
    let mut on_examples = Vec::new();
    for sv in &archive.spawns {
        let pkt = &sv.spawn;
        *sections_all.entry(pkt.section.to_ascii_lowercase()).or_default() += 1;
        let rec = SaveObjectRecord {
            spawn: pkt.clone(),
            update_msg_id: M_UPDATE,
            update_payload: sv.update_packet.clone(),
        };
        let ent = match ScopAlifeEntity::from_save_object(&rec) {
            Ok(e) => { parsed_ok += 1; e }
            Err(_) => { parsed_err += 1; continue; }
        };
        let gvid = ent.game_vertex_id();
        let vertex = archive.game_graph.vertices.get(usize::from(gvid));
        if vertex.is_none() { no_gvid += 1; if no_gvid < 5 { println!("no vertex for gvid={} section={}", gvid, pkt.section); } }
        let Some(vertex) = vertex else { continue; };
        *gvid_levels.entry(vertex.level_id).or_default() += 1;
        let lower = pkt.section.to_ascii_lowercase();
        if lower.contains("stalker") && stalker_examples.len() < 5 {
            stalker_examples.push((pkt.section.clone(), pkt.name_replace.clone(), pkt.position, pkt.angle, gvid, vertex.level_id, pkt.id, pkt.parent_id, ent.alife().flags));
        }
        if vertex.level_id != level_id { continue; }
        *sections_on.entry(lower.clone()).or_default() += 1;
        let vis = ent.payload.visual().map(|v| v.visual_name.clone()).unwrap_or_default();
        if !vis.is_empty() { with_visual += 1; }
        if on_examples.len() < 25 {
            on_examples.push((pkt.section.clone(), pkt.name_replace.clone(), pkt.position, pkt.angle, vis, ent.game_vertex_id(), pkt.id, pkt.parent_id, pkt.game_type, ent.alife().flags));
        }
    }
    let mut sa: Vec<_> = sections_all.into_iter().collect();
    sa.sort_by(|a, b| b.1.cmp(&a.1));
    println!("sections_all total={} top50={:?}", sa.len(), sa.iter().take(50).collect::<Vec<_>>());
    let mut so: Vec<_> = sections_on.into_iter().collect();
    so.sort_by(|a, b| b.1.cmp(&a.1));
    println!("parsed_ok={} parsed_err={} no_gvid={} with_visual_on={}", parsed_ok, parsed_err, no_gvid, with_visual);
    println!("gvid_levels={:?}", gvid_levels);
    println!("sections_on total={} {:?}", so.len(), so);
    for e in stalker_examples { println!("STALKER {:?}", e); }
    for e in on_examples { println!("ON {:?}", e); }
    println!("INVALID_OBJECT_ID={}", INVALID_OBJECT_ID);
}
