use std::io::{self, BufRead, Cursor, Read};
use watchdog::{watch, Outcome};

struct Failing;
impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "boom"))
    }
}

#[test]
fn bye_is_clean_exit() {
    assert_eq!(watch(Cursor::new("bye\n")), Outcome::CleanExit);
}

#[test]
fn pings_then_eof_is_app_died() {
    assert_eq!(watch(Cursor::new("ping\nping\n")), Outcome::AppDied);
}

#[test]
fn empty_input_is_app_died() {
    assert_eq!(watch(Cursor::new("")), Outcome::AppDied);
}

#[test]
fn read_error_is_app_died() {
    let r: Box<dyn BufRead> = Box::new(io::BufReader::new(Failing));
    assert_eq!(watch(r), Outcome::AppDied);
}
