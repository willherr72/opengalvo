mod common;
use common::*;

/// Replies to 0x0108..0x010B carry bytes 0x00..0x27 in positions 2..12;
/// 0x0102 reports state 2; anything else echoes the opcode.
fn mac_or_state_reply(last: &[u8]) -> Vec<u8> {
    if last.len() >= 2 && last[0] == 0x01 && (0x08..=0x0B).contains(&last[1]) {
        let k = (last[1] - 8) as usize;
        let mut r = vec![last[0], last[1]];
        r.extend((0..10).map(|i| (10 * k + i) as u8));
        return r;
    }
    if last.len() >= 2 && last[0] == 0x01 && last[1] == 0x02 {
        return status_reply(last, 2);
    }
    status_reply(last, 0)
}

#[test]
fn echo_feeds_the_chips_own_mac_back() {
    let (mut b, log) = scripted_board(|last| mac_or_state_reply(last));
    assert!(dbk2jp::unlock::unlock_echo(&mut b));
    let sent: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|w| w.ep == 0x06)
        .map(|w| hex(&w.bytes))
        .collect();
    let expect_mac: String = (0u8..32).map(|i| format!("{:02X}", i)).collect();
    assert!(sent.contains(&format!("0C5D0000{}", expect_mac)));
    let i = sent.iter().position(|s| s.starts_with("0C5D0000")).unwrap();
    assert!(sent[i + 1].starts_with("0C5C7727") && sent[i + 2] == "0C5C8888");
}

#[test]
fn unlock_skips_everything_when_already_unlocked() {
    let (mut b, log) = scripted_board(|last| status_reply(last, 2));
    assert!(dbk2jp::unlock::unlock(&mut b, None, true));
    let n = log.lock().unwrap().len();
    assert_eq!(n, 1, "only the 0x0102 probe should be sent");
}
