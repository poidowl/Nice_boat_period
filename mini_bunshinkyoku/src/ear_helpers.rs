// Shared by the live caption workers and mimi_kansa.
const SPEECH_TRANSCRIBER_SWIFT_SRC: &str = r#"import Foundation
import Speech
import AVFoundation

func sanitizeField(_ s: String) -> String {
    return s
        .replacingOccurrences(of: "\t", with: " ")
        .replacingOccurrences(of: "\r", with: " ")
        .replacingOccurrences(of: "\n", with: " ")
        .trimmingCharacters(in: .whitespacesAndNewlines)
}

@available(macOS 26.0, *)
func prepareAsset(_ module: any SpeechModule) async throws -> Bool {
    let modules = [module]
    if await AssetInventory.status(forModules: modules) != .installed {
        if CommandLine.arguments.contains("--installed-only") {
            print("STATUS\tasset")
            return false
        }
        if let req = try await AssetInventory.assetInstallationRequest(supporting: modules) {
            try await req.downloadAndInstall()
        }
    }
    if CommandLine.arguments.contains("--prepare") {
        if await AssetInventory.status(forModules: modules) == .installed {
            print("STATUS\tready")
        } else {
            print("STATUS\tasset")
        }
        return false
    }
    return true
}

@available(macOS 26.0, *)
func analyze(_ url: URL, _ module: any SpeechModule, _ analyzer: SpeechAnalyzer) async throws {
    guard let fmt = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module]) else {
        throw CocoaError(.fileReadUnsupportedScheme)
    }
    let source = try AVAudioFile(forReading: url)
    let tmp = url.deletingLastPathComponent().appendingPathComponent(UUID().uuidString + ".wav")
    let convert = source.fileFormat.sampleRate != fmt.sampleRate
    defer { if convert { try? FileManager.default.removeItem(at: tmp) } }
    if convert {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/afconvert")
        proc.arguments = ["-f", "WAVE", "-d", "LEI16@\(Int(fmt.sampleRate))", "-c", "1", url.path, tmp.path]
        try proc.run()
        proc.waitUntilExit()
        guard proc.terminationStatus == 0 else { throw CocoaError(.fileReadCorruptFile) }
    }
    let file = try AVAudioFile(forReading: convert ? tmp : url,
                               commonFormat: fmt.commonFormat, interleaved: fmt.isInterleaved)
    if CommandLine.arguments.contains("--installed-only") {
        // Own the input through EOF and finalization, including any converted file.
        let (stream, sink) = AsyncStream<AnalyzerInput>.makeStream()
        defer { sink.finish() }
        while file.framePosition < file.length {
            guard let block = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 4096)
                else { throw CocoaError(.fileReadCorruptFile) }
            try file.read(into: block)
            guard block.frameLength > 0 else { throw CocoaError(.fileReadCorruptFile) }
            sink.yield(AnalyzerInput(buffer: block))
        }
        sink.finish()
        _ = try await analyzer.analyzeSequence(stream)
        try await analyzer.finalizeAndFinishThroughEndOfInput()
    } else if let last = try await analyzer.analyzeSequence(from: file) {
        try await analyzer.finalizeAndFinish(through: last)
    } else {
        await analyzer.cancelAndFinishNow()
    }
}

@main
struct MimiSpeechTranscriberMain {
    static func main() async {
        guard CommandLine.arguments.count >= 2 else {
            print("STATUS\tspeech_transcriber:bad_args\t\t")
            return
        }
        guard #available(macOS 26.0, *) else {
            print("STATUS\tspeech_transcriber:unsupported")
            return
        }
        let wavURL = URL(fileURLWithPath: CommandLine.arguments[1])
        let live = CommandLine.arguments.contains("--installed-only")
        var phase = "asset"
        let ja = Locale(identifier: "ja-JP")

        do {
            if !CommandLine.arguments.contains("--dictation"), SpeechTranscriber.isAvailable,
               let locale = await SpeechTranscriber.supportedLocale(equivalentTo: ja) {
                let t = SpeechTranscriber(
                    locale: locale,
                    transcriptionOptions: [],
                    reportingOptions: live ? [.volatileResults] : [],
                    attributeOptions: []
                )
                guard try await prepareAsset(t) else { return }
                let analyzer = SpeechAnalyzer(modules: [t])
                let collector = Task<String, Error> {
                    var finalText = ""
                    var pending = ""
                    do {
                        for try await res in t.results {
                            let chunk = String(res.text.characters)
                            if res.isFinal {
                                finalText += chunk
                                pending = ""
                            } else if live {
                                pending = chunk
                            }
                            if live {
                                let partial = sanitizeField(finalText + pending)
                                if !partial.isEmpty {
                                    print("PARTIAL\t\(partial)")
                                    fflush(stdout)
                                }
                            }
                        }
                    } catch {
                        if !live || sanitizeField(finalText + pending).isEmpty { throw error }
                    }
                    return finalText + pending
                }
                phase = "input"
                do {
                    try await analyze(wavURL, t, analyzer)
                } catch {
                    await analyzer.cancelAndFinishNow()
                    if live, let partial = try? await collector.value, !sanitizeField(partial).isEmpty {
                        print("STATUS\tspeech_transcriber:ok\t\(sanitizeField(partial))\t")
                        return
                    }
                    throw error
                }
                phase = "decode"
                let text = sanitizeField(try await collector.value)
                if !text.isEmpty {
                    print("STATUS\tspeech_transcriber:ok\t\(text)\t")
                    return
                }
                print("STATUS\tspeech_transcriber:empty\t\t")
                return
            }

            if !CommandLine.arguments.contains("--speech"), let locale = await DictationTranscriber.supportedLocale(equivalentTo: ja) {
                let d = DictationTranscriber(locale: locale, preset: live ? .progressiveShortDictation : .shortDictation)
                guard try await prepareAsset(d) else { return }
                let analyzer = SpeechAnalyzer(modules: [d])
                let collector = Task<String, Error> {
                    var finalText = ""
                    var pending = ""
                    do {
                        for try await res in d.results {
                            let chunk = String(res.text.characters)
                            if res.isFinal {
                                finalText += chunk
                                pending = ""
                            } else if live {
                                pending = chunk
                            }
                            if live {
                                let partial = sanitizeField(finalText + pending)
                                if !partial.isEmpty {
                                    print("PARTIAL\t\(partial)")
                                    fflush(stdout)
                                }
                            }
                        }
                    } catch {
                        if !live || sanitizeField(finalText + pending).isEmpty { throw error }
                    }
                    return finalText + pending
                }
                phase = "input"
                do {
                    try await analyze(wavURL, d, analyzer)
                } catch {
                    await analyzer.cancelAndFinishNow()
                    if live, let partial = try? await collector.value, !sanitizeField(partial).isEmpty {
                        print("STATUS\tdictation_transcriber:ok\t\(sanitizeField(partial))\t")
                        return
                    }
                    throw error
                }
                phase = "decode"
                let text = sanitizeField(try await collector.value)
                if !text.isEmpty {
                    print("STATUS\tdictation_transcriber:ok\t\(text)\t")
                    return
                }
                print("STATUS\tdictation_transcriber:empty\t\t")
                return
            }

            print("STATUS\tspeech_transcriber:unsupported\t\t")
        } catch {
            if CommandLine.arguments.contains("--installed-only") {
                let e = error as NSError
                let root = (e.userInfo[NSUnderlyingErrorKey] as? NSError) ?? e
                let family: String
                if error is CancellationError { family = "cancel" }
                else if root.domain == NSOSStatusErrorDomain { family = "os" }
                else if root.domain == NSCocoaErrorDomain { family = "cocoa" }
                else if root.domain == NSPOSIXErrorDomain { family = "posix" }
                else if root.domain == "kLSRErrorDomain" { family = "lsr" }
                else if root.domain.contains("Assistant") { family = "assistant" }
                else if root.domain.contains("Speech") { family = "speech" }
                else { family = "other" }
                print("STATUS\tapple_error\t\(root.code)\t\(phase)\t\(family)")
                return
            }
            let errTag = sanitizeField(String(describing: error))
            print("STATUS\tspeech_transcriber:err\t\(errTag)\t")
        }
    }
}
"#;

const SFSPEECH_INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>jp.poidowl.nukumi.mimi-kansa</string>
  <key>CFBundleName</key>
  <string>mimi_kansa</string>
  <key>CFBundleVersion</key>
  <string>1.0</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>文心局オンエア音声の読み上げ不備をオンデバイス監査するために使用します。</string>
</dict>
</plist>
"#;

const SFSPEECH_OBJC_SRC: &str = r#"#import <Foundation/Foundation.h>
#import <Speech/Speech.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreFoundation/CoreFoundation.h>
#include <stdio.h>
#include <string.h>

static NSString *sanitizeTab(NSString *s) {
    if (!s) return @"";
    NSString *a = [s stringByReplacingOccurrencesOfString:@"\t" withString:@" "];
    a = [a stringByReplacingOccurrencesOfString:@"\r" withString:@" "];
    return [a stringByReplacingOccurrencesOfString:@"\n" withString:@" "];
}

static BOOL hasKanji(NSString *s) {
    for (NSUInteger i = 0; i < s.length; i++) {
        unichar c = [s characterAtIndex:i];
        if ((c >= 0x4E00 && c <= 0x9FFF) || (c >= 0x3400 && c <= 0x4DBF) || c == 0x3005) {
            return YES;
        }
    }
    return NO;
}

static NSString *kataToHira(NSString *s) {
    NSMutableString *out = [NSMutableString stringWithCapacity:s.length];
    for (NSUInteger i = 0; i < s.length; i++) {
        unichar c = [s characterAtIndex:i];
        if (c >= 0x30A1 && c <= 0x30F6) {
            unichar h = c - 0x60;
            [out appendString:[NSString stringWithCharacters:&h length:1]];
        } else if (c >= 0xFF10 && c <= 0xFF19) {
            unichar d = c - 0xFF10 + '0';
            [out appendString:[NSString stringWithCharacters:&d length:1]];
        } else if (c != ' ' && c != 0x3000) {
            [out appendString:[NSString stringWithCharacters:&c length:1]];
        }
    }
    return out;
}

static NSString *toHiragana(NSString *s) {
    if (!s || s.length == 0) return @"";
    CFLocaleRef loc = CFLocaleCreate(kCFAllocatorDefault, CFSTR("ja"));
    CFStringTokenizerRef tok = CFStringTokenizerCreate(
        kCFAllocatorDefault,
        (__bridge CFStringRef)s,
        CFRangeMake(0, (CFIndex)s.length),
        kCFStringTokenizerUnitWordBoundary,
        loc
    );
    NSMutableString *acc = [NSMutableString string];
    NSUInteger cursor = 0;
    while (CFStringTokenizerAdvanceToNextToken(tok) != kCFStringTokenizerTokenNone) {
        CFRange r = CFStringTokenizerGetCurrentTokenRange(tok);
        if (r.location > (CFIndex)cursor) {
            [acc appendString:[s substringWithRange:NSMakeRange(cursor, (NSUInteger)r.location - cursor)]];
        }
        NSString *sub = [s substringWithRange:NSMakeRange((NSUInteger)r.location, (NSUInteger)r.length)];
        if (hasKanji(sub)) {
            CFTypeRef lat = CFStringTokenizerCopyCurrentTokenAttribute(tok, kCFStringTokenizerAttributeLatinTranscription);
            if (lat) {
                CFMutableStringRef mut = CFStringCreateMutableCopy(kCFAllocatorDefault, 0, (CFStringRef)lat);
                CFStringTransform(mut, NULL, kCFStringTransformLatinHiragana, false);
                [acc appendString:(__bridge NSString *)mut];
                CFRelease(mut);
                CFRelease(lat);
            } else {
                [acc appendString:sub];
            }
        } else {
            [acc appendString:sub];
        }
        cursor = (NSUInteger)(r.location + r.length);
    }
    if (cursor < s.length) {
        [acc appendString:[s substringFromIndex:cursor]];
    }
    if (tok) CFRelease(tok);
    if (loc) CFRelease(loc);
    return kataToHira(acc);
}

static NSDictionary *recognizeOnce(SFSpeechRecognizer *rec, NSURL *wavURL, BOOL forceOnDevice, BOOL live, NSTimeInterval timeoutSec) {
    SFSpeechAudioBufferRecognitionRequest *stream = live ? [SFSpeechAudioBufferRecognitionRequest new] : nil;
    SFSpeechRecognitionRequest *req = stream;
    if (!live) req = [[SFSpeechURLRecognitionRequest alloc] initWithURL:wavURL];
    AVAudioFile *input = nil;
    if (live) {
        NSError *err = nil;
        input = [[AVAudioFile alloc] initForReading:wavURL error:&err];
        if (!input || input.length <= 0)
            return @{@"text": @"", @"err": @(err ? err.code : -1), @"done": @YES};
    }
    req.shouldReportPartialResults = live;
    if (forceOnDevice) {
        req.requiresOnDeviceRecognition = YES;
    }
    __block BOOL done = NO;
    __block NSString *bestText = @"";
    __block NSInteger errCode = 0;
    __block BOOL isLSR = NO;
    SFSpeechRecognitionTask *task = [rec recognitionTaskWithRequest:req resultHandler:^(SFSpeechRecognitionResult * _Nullable result, NSError * _Nullable error) {
        if (result != nil && result.bestTranscription != nil) {
            if (result.bestTranscription.formattedString.length > 0) {
                bestText = [result.bestTranscription.formattedString copy];
            }
            if (result.isFinal) {
                done = YES;
            }
        }
        if (error != nil) {
            errCode = error.code;
            isLSR = [error.domain isEqualToString:@"kLSRErrorDomain"];
            done = YES;
        }
    }];
    if (live) {
        while (input.framePosition < input.length) {
            AVAudioPCMBuffer *buf = [[AVAudioPCMBuffer alloc] initWithPCMFormat:input.processingFormat frameCapacity:4096];
            NSError *err = nil;
            if (!buf || ![input readIntoBuffer:buf error:&err] || buf.frameLength == 0) {
                [task cancel];
                return @{@"text": @"", @"err": @(err ? err.code : -2), @"done": @YES};
            }
            [stream appendAudioPCMBuffer:buf];
        }
        [stream endAudio];
    }
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:timeoutSec];
    while (!done && [[NSDate date] compare:deadline] == NSOrderedAscending) {
        [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.04]];
    }
    NSDictionary *answer = @{@"text": bestText, @"err": @(errCode), @"lsr": @(isLSR), @"done": @(done)};
    [task cancel];
    return answer;
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        if (argc < 3) {
            printf("STATUS\tbad_args\t\t\n");
            return 0;
        }
        NSString *wavPath = [NSString stringWithUTF8String:argv[1]];
        NSString *flagPath = [NSString stringWithUTF8String:argv[2]];
        BOOL localOnly = argc > 3 && strcmp(argv[3], "--local") == 0;
        SFSpeechRecognizerAuthorizationStatus st = [SFSpeechRecognizer authorizationStatus];
        if (localOnly && st != SFSpeechRecognizerAuthorizationStatusAuthorized) {
            printf("STATUS\tunauthorized\n");
            return 0;
        }
        if (st == SFSpeechRecognizerAuthorizationStatusNotDetermined) {
            if (![[NSFileManager defaultManager] fileExistsAtPath:flagPath]) {
                [@"1\n" writeToFile:flagPath atomically:YES encoding:NSUTF8StringEncoding error:nil];
                __block BOOL authDone = NO;
                __block SFSpeechRecognizerAuthorizationStatus newSt = st;
                [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus status) {
                    newSt = status;
                    authDone = YES;
                }];
                NSDate *authDeadline = [NSDate dateWithTimeIntervalSinceNow:2.5];
                while (!authDone && [[NSDate date] compare:authDeadline] == NSOrderedAscending) {
                    [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.04]];
                }
                st = newSt;
            }
            if (st != SFSpeechRecognizerAuthorizationStatusAuthorized) {
                printf("STATUS\tauth_pending\t\t\n");
                return 0;
            }
        }
        if (st != SFSpeechRecognizerAuthorizationStatusAuthorized) {
            printf("STATUS\tunauthorized\t\t\n");
            return 0;
        }
        NSLocale *loc = [[NSLocale alloc] initWithLocaleIdentifier:@"ja-JP"];
        SFSpeechRecognizer *rec = [[SFSpeechRecognizer alloc] initWithLocale:loc];
        if (rec == nil || !rec.isAvailable) {
            printf("STATUS\tunavailable\t\t\n");
            return 0;
        }
        NSURL *wavURL = [NSURL fileURLWithPath:wavPath];
        if (rec.supportsOnDeviceRecognition) {
            NSTimeInterval start = NSProcessInfo.processInfo.systemUptime;
            NSDictionary *r1 = recognizeOnce(rec, wavURL, YES, localOnly, localOnly ? 4.1 : 3.2);
            // Retry only a fast local service refusal, never authorization failures.
            if (localOnly && [r1[@"lsr"] boolValue] && [r1[@"err"] longValue] == 201 &&
                ![r1[@"text"] length] && NSProcessInfo.processInfo.systemUptime - start < 1.5) {
                [NSThread sleepForTimeInterval:0.35];
                NSTimeInterval left = 4.1 - (NSProcessInfo.processInfo.systemUptime - start);
                if (left > 0.5) r1 = recognizeOnce(rec, wavURL, YES, YES, left);
            }
            NSString *t1 = r1[@"text"];
            if (t1.length > 0) {
                NSString *h1 = toHiragana(t1);
                printf("STATUS\ton_device_ok\t%s\t%s\n", sanitizeTab(t1).UTF8String, sanitizeTab(h1).UTF8String);
                return 0;
            }
            if (localOnly) {
                long code = [r1[@"err"] longValue];
                if (![r1[@"done"] boolValue]) printf("STATUS\tsfs_timeout\n");
                else if (code && code != 1110) printf("STATUS\tsfs_error\t%ld\t%s\n", code, [r1[@"lsr"] boolValue] ? "lsr" : "other");
                else printf("STATUS\tempty\n");
                return 0;
            }
        }
        if (localOnly) {
            printf("STATUS\t%s\n", rec.supportsOnDeviceRecognition ? "empty" : "unsupported");
            return 0;
        }
        NSDictionary *r2 = recognizeOnce(rec, wavURL, NO, NO, 3.2);
        NSString *t2 = r2[@"text"];
        if (t2.length > 0) {
            NSString *h2 = toHiragana(t2);
            printf("STATUS\tok\t%s\t%s\n", sanitizeTab(t2).UTF8String, sanitizeTab(h2).UTF8String);
            return 0;
        }
        printf("STATUS\tempty\t\t\n");
        return 0;
    }
}
"#;

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

pub fn run_command_with_timeout(mut cmd: Command, timeout: Duration) -> Option<String> {
    run_timed(cmd, timeout, false)
}

fn run_timed(mut cmd: Command, timeout: Duration, partial: bool) -> Option<String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    // Drain while running so incremental transcripts cannot fill the pipe.
    let mut pipe = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        if pipe.read_to_end(&mut bytes).is_ok() { let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned()); }
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return rx.recv_timeout(Duration::from_millis(100)).ok();
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    if partial { return rx.recv_timeout(Duration::from_millis(100)).ok(); }
                    return None;
                }
                thread::sleep(Duration::from_millis(35));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub fn ensure_macos_speech_transcriber_helper(spool_dir: &Path) -> Option<PathBuf> {
    let hash = fnv1a_32(SPEECH_TRANSCRIBER_SWIFT_SRC.as_bytes());
    let bin_path = spool_dir.join(format!("mimi_speech_transcriber_{:08x}", hash));
    if bin_path.is_file() {
        return Some(bin_path);
    }
    let neg_marker = spool_dir.join(format!("mimi_speech_transcriber_{:08x}.unsupported", hash));
    if let Ok(meta) = fs::metadata(&neg_marker) {
        let fresh = meta
            .modified()
            .ok()
            .and_then(|m| SystemTime::now().duration_since(m).ok())
            .map(|d| d.as_secs() < 600)
            .unwrap_or(false);
        if fresh {
            return None;
        }
    }

    let _ = fs::create_dir_all(spool_dir);
    let src_path = spool_dir.join("mimi_speech_transcriber.swift");
    let tmp_bin = spool_dir.join(format!("mimi_speech_transcriber_{:08x}.tmp", hash));
    fs::write(&src_path, SPEECH_TRANSCRIBER_SWIFT_SRC).ok()?;

    let try_build = |dev_dir: Option<&str>| -> bool {
        let _ = fs::remove_file(&tmp_bin);
        let mut cmd = Command::new("/usr/bin/xcrun");
        if let Some(d) = dev_dir {
            cmd.env("DEVELOPER_DIR", d);
        }
        cmd.args(["swiftc", "-parse-as-library", "-Onone"])
            .arg(&src_path)
            .arg("-o")
            .arg(&tmp_bin)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(log) = fs::File::create(spool_dir.join("swift-build.log")) {
            cmd.stderr(log);
        }
        cmd.status().map(|s| s.success()).unwrap_or(false) && tmp_bin.is_file()
    };

    let built = try_build(None)
        || (Path::new("/Applications/Xcode.app/Contents/Developer").is_dir()
            && try_build(Some("/Applications/Xcode.app/Contents/Developer")));
    if !built {
        let _ = fs::remove_file(&tmp_bin);
        let _ = fs::write(&neg_marker, b"sdk_lt_26\n");
        return None;
    }
    let _ = fs::remove_file(&neg_marker);
    fs::rename(&tmp_bin, &bin_path).ok()?;
    Some(bin_path)
}

#[cfg(target_os = "macos")]
pub fn ensure_macos_sfspeech_helper(spool_dir: &Path) -> Option<PathBuf> {
    let hash = fnv1a_32(SFSPEECH_OBJC_SRC.as_bytes()) ^ fnv1a_32(SFSPEECH_INFO_PLIST.as_bytes());
    let bin_path = spool_dir.join(format!("mimi_sfspeech_{:08x}", hash));
    if bin_path.is_file() {
        return Some(bin_path);
    }
    let _ = fs::create_dir_all(spool_dir);
    let src_path = spool_dir.join("mimi_sfspeech.m");
    let plist_path = spool_dir.join("mimi_sfspeech_Info.plist");
    let tmp_bin = spool_dir.join(format!("mimi_sfspeech_{:08x}.tmp", hash));
    fs::write(&src_path, SFSPEECH_OBJC_SRC).ok()?;
    fs::write(&plist_path, SFSPEECH_INFO_PLIST).ok()?;

    // Pass sectcreate as exact 4 linker args so paths with spaces/utf8 work cleanly
    let mut link_cmd = Command::new("/usr/bin/clang");
    link_cmd
        .args(["-O2", "-fobjc-arc"])
        .arg(&src_path)
        .args([
            "-framework",
            "Foundation",
            "-framework",
            "AVFoundation",
            "-framework",
            "Speech",
            "-framework",
            "CoreFoundation",
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__info_plist",
            "-Xlinker",
        ])
        .arg(&plist_path)
        .arg("-o")
        .arg(&tmp_bin);
    let status = link_cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if !status.success() || !tmp_bin.is_file() {
        let _ = fs::remove_file(&tmp_bin);
        return None;
    }
    fs::rename(&tmp_bin, &bin_path).ok()?;
    Some(bin_path)
}
