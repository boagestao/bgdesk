import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/models/model.dart';

void main() {
  ConnectionErrorAction action(String text,
          {bool hasRetry = false,
          bool established = false,
          String type = 'error',
          String title = 'Connection Error'}) =>
      connectionErrorAction(
          type: type,
          title: title,
          text: text,
          hasRetry: hasRetry,
          established: established);

  test('a network failure before the session is established asks', () {
    expect(action('connection_failed_check_internet'),
        ConnectionErrorAction.askToReconnect);
    expect(action('Connection reset by peer', hasRetry: true),
        ConnectionErrorAction.askToReconnect);
  });

  test('an established session the network dropped resumes silently', () {
    for (final text in [
      'connection_failed_check_internet',
      'Remote desktop is offline',
    ]) {
      expect(action(text, established: true),
          ConnectionErrorAction.resumeSilently);
    }
    expect(action('Timeout', hasRetry: true, established: true),
        ConnectionErrorAction.resumeSilently);
  });

  test('explicit closes keep the usual message box', () {
    for (final established in [false, true]) {
      // Rust's check_if_retry already refuses these.
      expect(action('Closed manually by the peer', established: established),
          ConnectionErrorAction.none);
      expect(action('Remote desktop is offline'), ConnectionErrorAction.none);
      expect(
          action('connection_failed_check_internet',
              established: established, type: 'info'),
          ConnectionErrorAction.none);
      expect(
          action('connection_failed_check_internet',
              established: established, title: 'Privacy mode'),
          ConnectionErrorAction.none);
    }
  });

  test('silent attempts stop when the window is over', () {
    int? delay(int elapsedMs, int backoff) =>
        silentReconnectDelaySecs(Duration(milliseconds: elapsedMs), backoff);
    expect(delay(0, 1), 1);
    expect(delay(1000, 2), 2);
    expect(delay(3000, 4), 4);
    // Never past the window's end.
    expect(delay(7000, 8), 3);
    expect(delay(9500, 16), 1);
    expect(delay(0, 0), 1);
    expect(delay(kSilentReconnectWindowSecs * 1000, 1), isNull);
    expect(delay(60000, 1), isNull);
  });
}
