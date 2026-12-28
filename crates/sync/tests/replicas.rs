use serde_json::{Value, json};
use synapbuddy_sync::{Files, Replica};
use uuid::Uuid;

const MANIFEST: &str = ".synap/workspace.json";
const DRAWING: &str = "drawings/sketch.drawing.json";
const TABLE: &str = "data/test.table.json";
const CANVAS: &str = "canvases/map.canvas.json";

fn write(files: &mut Files, path: &str, data: Value) {
    files.insert(path.into(), data.to_string());
}
fn read(files: &Files, path: &str) -> Value {
    serde_json::from_str(&files[path]).unwrap()
}
fn note(id: Uuid) -> String {
    format!("Notes/{id}.md")
}
fn manifest(notes: &[Uuid], trash: &[Uuid]) -> Value {
    json!({"version":1,"id":Uuid::from_u128(1),"active":notes[0],"notes":notes,"trash":trash})
}
fn seed() -> (Files, Uuid) {
    let mut files = Files::new();
    let id = Uuid::new_v4();
    write(&mut files, MANIFEST, manifest(&[id], &[]));
    files.insert(note(id),format!("---\r\nid: {id}\r\n# external\r\nrevision: 1\r\n---\r\n# Intro\r\nRock 🧗 one two three."));
    (files, id)
}
fn replicas(files: &Files) -> (Replica, Replica) {
    let mut a = Replica::default();
    let initial = a.capture(files).unwrap().unwrap();
    let b = Replica::restore(&initial).unwrap();
    assert_eq!(a.capture(files).unwrap(), None);
    (a, b)
}
fn exchange(a: &mut Replica, b: &mut Replica, left: Vec<u8>, right: Vec<u8>) -> Files {
    a.apply(&right).unwrap();
    b.apply(&left).unwrap();
    a.apply(&right).unwrap();
    let result = a.files().unwrap();
    assert_eq!(a.capture(&result).unwrap(), None);
    assert_eq!(result, b.files().unwrap());
    result
}
#[test]
fn metadata_edit_and_remote_revision_bump_both_survive() {
    let (mut files, id) = seed();
    let path = note(id);
    let (mut a, mut b) = replicas(&files);
    let old = files[&path].clone();
    files.insert(
        path.clone(),
        old.replace("# external", "# external\r\ntags: [demo]"),
    );
    let left = a.capture(&files).unwrap().unwrap();
    files.insert(
        path.clone(),
        old.replace("revision: 1", "revision: 2")
            .replace("Intro", "Title"),
    );
    let right = b.capture(&files).unwrap().unwrap();
    let result = exchange(&mut a, &mut b, left, right);
    assert_eq!(
        result[&path],
        files[&path].replace("# external", "# external\r\ntags: [demo]")
    );
}

#[test]
fn offline_restart_and_external_multi_edit_merge_with_typing() {
    let (mut files, id) = seed();
    let path = note(id);
    let (mut a, mut b) = replicas(&files);
    let mut external = files.clone();
    external.insert(
        path.clone(),
        files[&path]
            .replace("Intro", "Łódź")
            .replace("three.", "🖊 end")
            .replace("revision: 1", "revision: 2"),
    );
    a.capture(&external).unwrap();
    let mut restarted = Replica::restore(&a.snapshot()).unwrap();
    assert_eq!(restarted.capture(&external).unwrap(), None);
    files.insert(
        path.clone(),
        files[&path]
            .replace("two", "both")
            .replace("revision: 1", "revision: 2"),
    );
    b.capture(&files).unwrap();
    let (left, right) = (restarted.snapshot(), b.snapshot());
    let result = exchange(&mut restarted, &mut b, left, right);
    assert_eq!(result[&path], external[&path].replace("two", "both"));
}
#[test]
fn concurrent_stroke_move_recolor_label_and_style_changes() {
    let (mut files, _) = seed();
    let mut shape = json!({"version":1,"kind":"drawing","id":Uuid::new_v4(),"strokes":[
        {"id":Uuid::new_v4(),"shape":"rectangle","points":[[0.1,0.2],[0.2,0.3]],"color":"#007700","width":2}
    ]});
    write(&mut files, DRAWING, shape.clone());
    let (mut a, mut b) = replicas(&files);
    let mut moved = shape.clone();
    moved["strokes"][0]["points"] = json!([[0.7, 0.8], [0.8, 0.9]]);
    moved["strokes"][0]["style"] = json!({"opacity":0.5});
    write(&mut files, DRAWING, moved.clone());
    let left = a.capture(&files).unwrap().unwrap();
    shape["strokes"][0]["text"] = json!("Hello");
    shape["strokes"][0]["color"] = json!("#9900AA");
    shape["strokes"][0]["style"] = json!({"fill":"#778899"});
    write(&mut files, DRAWING, shape);
    let right = b.capture(&files).unwrap().unwrap();
    let result = exchange(&mut a, &mut b, left, right);
    let sketch = read(&result, DRAWING);
    let stroke = &sketch["strokes"][0];
    assert_eq!(stroke["points"], moved["strokes"][0]["points"]);
    assert_eq!(stroke["text"], "Hello");
    assert_eq!(stroke["color"], "#9900AA");
    assert_eq!(stroke["style"]["fill"], "#778899");
    assert_eq!(stroke["style"]["opacity"], 0.5);
}
#[test]
fn cells_in_same_row_and_concurrent_appends_survive() {
    let (mut files, _) = seed();
    let mut table = json!({"version":1,"kind":"table","id":Uuid::new_v4(),"columns":[
        {"id":"a","name":"A","type":"text"},{"id":"b","name":"B","type":"number"}],
        "rows":[{"id":Uuid::new_v4(),"values":{}}]});
    write(&mut files, TABLE, table.clone());
    let (mut a, mut b) = replicas(&files);
    let mut edited = table.clone();
    edited["rows"][0]["values"]["a"] = json!("abc");
    edited["rows"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":Uuid::new_v4(),"values":{}}));
    write(&mut files, TABLE, edited);
    let left = a.capture(&files).unwrap().unwrap();
    table["rows"][0]["values"]["b"] = json!(52);
    table["rows"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":Uuid::new_v4(),"values":{}}));
    write(&mut files, TABLE, table);
    let right = b.capture(&files).unwrap().unwrap();
    let result = exchange(&mut a, &mut b, left, right);
    let merged = read(&result, TABLE);
    assert_eq!(merged["rows"][0]["values"], json!({"a":"abc","b":52}));
    assert_eq!(merged["rows"].as_array().unwrap().len(), 3);
}
#[test]
fn deleted_card_does_not_leave_dangling_links() {
    let (mut files, _) = seed();
    let (x, y) = (Uuid::new_v4(), Uuid::new_v4());
    let mut map = json!({"version":1,"kind":"canvas","id":Uuid::new_v4(),"cards":[
        {"id":x,"text":"First","x":0.2,"y":0.3},{"id":y,"text":"Second","x":0.4,"y":0.5}],"links":[]});
    write(&mut files, CANVAS, map.clone());
    let (mut a, mut b) = replicas(&files);
    let mut removed = map.clone();
    removed["cards"].as_array_mut().unwrap().remove(0);
    write(&mut files, CANVAS, removed);
    let left = a.capture(&files).unwrap().unwrap();
    map["links"] = json!([[x, y]]);
    map["cards"][0]["text"] = json!("Deleted");
    write(&mut files, CANVAS, map);
    let right = b.capture(&files).unwrap().unwrap();
    let result = exchange(&mut a, &mut b, left, right);
    let merged = read(&result, CANVAS);
    assert_eq!(merged["links"], json!([]));
    assert_eq!(merged["cards"].as_array().unwrap().len(), 1);
}
#[test]
fn concurrent_creation_and_trash_preserve_edits_and_local_selection() {
    let (mut files, id) = seed();
    let (mut a, mut b) = replicas(&files);
    let (x, y) = (Uuid::new_v4(), Uuid::new_v4());
    let mut deleted = files.clone();
    write(&mut deleted, MANIFEST, manifest(&[x], &[id]));
    deleted.insert(note(x), "local".into());
    let left = a.capture(&deleted).unwrap().unwrap();
    write(&mut files, MANIFEST, manifest(&[y, id], &[]));
    files.insert(note(y), "peer".into());
    files.insert(note(id), "edit".into());
    let right = b.capture(&files).unwrap().unwrap();
    a.apply(&right).unwrap();
    b.apply(&left).unwrap();
    let (one, two) = (a.files().unwrap(), b.files().unwrap());
    assert_eq!(read(&one, MANIFEST)["active"], json!(x));
    assert_eq!(read(&two, MANIFEST)["active"], json!(y));
    assert_eq!(read(&one, MANIFEST)["trash"], json!([id]));
    assert_eq!(read(&one, MANIFEST)["notes"], read(&two, MANIFEST)["notes"]);
    assert_eq!(one[&note(id)], "edit");
    assert_eq!(two[&note(x)], "local");
    let mut restored = one;
    write(&mut restored, MANIFEST, manifest(&[x, y, id], &[]));
    b.apply(&a.capture(&restored).unwrap().unwrap()).unwrap();
    assert_eq!(
        read(&b.files().unwrap(), MANIFEST)["notes"],
        json!([x, y, id])
    );
}
#[test]
fn invalid_local_or_remote_edits_leave_checkpoint_intact() {
    let (mut files, id) = seed();
    let (mut a, mut b) = replicas(&files);
    let before = a.files().unwrap();
    files.insert("drawings/../secret.drawing.json".into(), "{}".into());
    assert!(a.capture(&files).is_err());
    assert!(a.apply(&[0x80]).is_err());
    assert_eq!(a.files().unwrap(), before);
    let mut changed = before;
    changed.insert(note(id), "changed".into());
    let update = b.capture(&changed).unwrap().unwrap();
    assert!(Replica::restore(&update).is_err());
    a.apply(&update).unwrap();
    assert_eq!(a.files().unwrap()[&note(id)], "changed");
}
