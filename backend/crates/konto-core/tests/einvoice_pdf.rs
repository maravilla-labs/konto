//! PDFs built to exhaust memory or time, and what reading them costs at most.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod einvoice_books;

use einvoice_books::{pdf_with, CII};
use flate2::{write::ZlibEncoder, Compression};
use konto_core::services::einvoice;
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

/// Counts what is allocated, to know the most a read ever held.
struct Counting;
static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(HELD.fetch_add(layout.size(), SeqCst) + layout.size(), SeqCst);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn packed(content: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(content).unwrap();
    encoder.finish().unwrap()
}

/// `1 0 obj <dictionary> stream ... endstream endobj`, as often as asked.
fn pdf(dictionary: &str, keyword: &str, body: &[u8], times: usize) -> Vec<u8> {
    let mut data = b"%PDF-1.7\n".to_vec();
    for number in 1..=times {
        data.extend(format!("{number} 0 obj {dictionary} {keyword}").bytes());
        data.extend(body);
        data.extend(b"\nendstream endobj\n");
    }
    data
}

/// Reads and reports the error, checking time and the memory held on the way.
fn read(name: &str, data: &[u8]) -> Result<(), String> {
    let before = HELD.load(SeqCst);
    PEAK.store(before, SeqCst);
    let started = Instant::now();
    let result = einvoice::read(data).map(|_| ()).map_err(|e| e.to_string());
    let most = PEAK.load(SeqCst) - before;
    println!("{name}: {} KB file, at most {} KB held, {:?}", data.len() / 1024, most / 1024, started.elapsed());
    assert!(most < 24 * 1024 * 1024, "{name}: {most} bytes held");
    assert!(started.elapsed().as_secs() < 20, "{name}");
    result
}

/// One test, so that nothing else allocates while a read is measured.
#[test]
fn hostile_pdfs_cost_little() {
    assert!(read("good", &pdf_with(CII)).is_ok());
    assert!(read("plain stream", &pdf("<< >>", "stream\n", CII.as_bytes(), 1)).is_ok());
    assert!(read("deflated", &pdf("<< /Filter /FlateDecode >>", "stream\r\n", &packed(CII.as_bytes()), 1)).is_ok());

    let spaces = vec![b' '; 200 * 1024 * 1024];
    let bomb = packed(&spaces);
    let xml_bomb = packed(&[b"<a xmlns=\"xsd:Invoice-2\">".as_slice(), &spaces].concat());
    drop(spaces);
    // An object stream that announces one object, whatever it holds.
    let lying = "<< /Type /ObjStm /N 1 /First 6 /Filter /FlateDecode >>";
    assert!(read("lying count", &pdf(lying, "stream\n", &bomb, 20)).is_err());
    // The keyword written in the ways readers disagree about.
    for keyword in ["stream\n", "stream\r\n", "stream\r", "stream   \n", "stream\t\n", "stream "] {
        assert!(read("keyword", &pdf("<< >>", keyword, &xml_bomb, 20)).is_err(), "{keyword:?}");
    }
    // A dictionary that does not begin where one would look for it.
    assert!(read("dictionary", &pdf("<< /A ( obj ) >>\n%obj\n", "stream\n", &xml_bomb, 20)).unwrap_err().contains("too large"));

    // Many streams, overlapping streams, and one that never ends.
    assert!(read("many", &pdf("<< >>", "stream\n", b"x", 3000)).unwrap_err().contains("too many"));
    let nested = [b"%PDF-1.7\n".to_vec(), b"stream\n".repeat(1000), vec![b' '; 5 << 20], b"endstream".to_vec()].concat();
    assert!(read("overlapping", &nested).unwrap_err().contains("too many"));
    assert!(read("no end", b"%PDF-1.7\n1 0 obj stream\nabc").is_err());
    // Each under the largest XML, all of them over the budget.
    let medium = packed(&[b"<a>".as_slice(), &vec![b' '; 4 << 20]].concat());
    assert!(read("budget", &pdf("<< >>", "stream\n", &medium, 20)).unwrap_err().contains("too much"));

    let other = packed(CII.replace("172.50", "173.50").as_bytes());
    let mut two = pdf("<< >>", "stream\n", &packed(CII.as_bytes()), 1);
    two.extend(pdf("<< >>", "stream\n", &other, 1));
    assert!(read("two invoices", &two).unwrap_err().contains("more than one"));
    assert!(read("none", &pdf("<< >>", "stream\n", b"BT ET", 1)).unwrap_err().contains("XML file"));
}
