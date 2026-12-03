//! 台本工房。今ある台本の言い回しをローカルの文章係に磨かせ、
//! 放送プログラムが読んでいる棚とお題ファイルへ置く。

use std::env;
use std::path::PathBuf;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use mini_bunshinkyoku::workshop::{run_workshop, WorkshopError, WorkshopJob, DEFAULT_LLM_MODEL};

fn main() {
    process::exit(match run() {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("台本工房: {}", msg);
            2
        }
    });
}

fn run() -> Result<i32, String> {
    let mut url = String::new();
    let mut model = String::from(DEFAULT_LLM_MODEL);
    let mut work = PathBuf::from("./work");
    let mut shelf: Option<PathBuf> = None;
    let mut count: usize = 3;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(0);
            }
            "--llm-url" => {
                url = args
                    .next()
                    .ok_or_else(|| "文章係の住所（--llm-url）がありません".to_string())?;
            }
            "--llm-model" => {
                model = args
                    .next()
                    .ok_or_else(|| "モデル名（--llm-model）がありません".to_string())?;
            }
            "--work" => {
                work = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "作業フォルダ（--work）がありません".to_string())?,
                );
            }
            "--shelf-dir" => {
                shelf = Some(PathBuf::from(args.next().ok_or_else(|| {
                    "棚フォルダ（--shelf-dir）がありません".to_string()
                })?));
            }
            "--count" => {
                let v = args
                    .next()
                    .ok_or_else(|| "本数（--count）がありません".to_string())?;
                count = v
                    .parse::<usize>()
                    .map_err(|_| "本数は1から6の数字です".to_string())?;
                if !(1..=6).contains(&count) {
                    return Err("本数は1から6です".to_string());
                }
            }
            other => {
                return Err(format!("分からない指定です: {}", other));
            }
        }
    }
    if url.is_empty() {
        print_help();
        return Err("文章係の住所（--llm-url）が必要です".to_string());
    }

    let shelf_dir = shelf.unwrap_or_else(|| work.join("shelf"));
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string());
    let job = WorkshopJob {
        llm_url: url,
        model,
        repo_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        work_dir: work,
        shelf_dir,
        count,
        stamp,
    };
    match run_workshop(&job) {
        Ok(report) if report.shelf_paths.is_empty() => {
            println!("台本工房: 検品を通った台本がなかったので、棚もお題もそのままです。");
            Ok(1)
        }
        Ok(report) => {
            println!("台本工房: 棚に{}本置きました。", report.shelf_paths.len());
            for path in &report.shelf_paths {
                println!("  {}", path.display());
            }
            if report.skipped > 0 {
                println!("検品で落としたものが{}本あります。", report.skipped);
            }
            if report.topics_added > 0 && report.topics_created {
                println!(
                    "お題ファイルを作りました。これまでのお題に、新しい{}行を足してあります。",
                    report.topics_added
                );
                println!("  {}", report.topics_path.display());
            } else if report.topics_added > 0 {
                println!(
                    "お題を{}行、末尾に足しました。今までの行はそのままです。",
                    report.topics_added
                );
                println!("  {}", report.topics_path.display());
            }
            println!("放送は、次に棚を読むときこの台本を拾います。画面の仕組みは同じです。");
            Ok(0)
        }
        Err(err) => Err(explain(&err)),
    }
}

fn explain(err: &WorkshopError) -> String {
    let msg = match err.code {
        "https_refused" => "住所が https です。http の住所だけ使えます",
        "not_http" => "住所は http:// から始めてください",
        "bad_url" => "住所の形が読めません",
        "connect_failed" => "その住所に繋がりませんでした",
        "io_failed" => "文章係とのやり取りが途中で切れました",
        "http_status" => "文章係がエラーを返しました",
        "empty_reply" => "文章係の返事が空でした",
        "write_failed" => "棚へ書けませんでした",
        _ => "台本を置けませんでした",
    };
    msg.to_string()
}

fn print_help() {
    println!(
        "台本工房\n\
         \n\
         今ある台本の言い回しを、ローカルの文章係に磨かせます。\n\
         磨いた台本は、放送が読んでいる棚とお題ファイルへ足します。\n\
         一回で磨くのは数本までです。一日分の時間割は作りません。\n\
         画面の仕組みは変えません。配信の鍵、配信の開始、work/STOP は人の手元のままです。\n\
         \n\
         使い方:\n\
           daihon_kobo --llm-url http://127.0.0.1:8090/v1/chat/completions [--work フォルダ] [--shelf-dir フォルダ] [--llm-model 名前] [--count 本数]\n\
         \n\
         --llm-url   放送の --llm-url と同じ、http:// で始まるチャットの入口\n\
         --work      放送プログラムと同じ作業フォルダ（省くと ./work）\n\
         --shelf-dir 棚フォルダ（省くと <work>/shelf）\n\
         --llm-model モデル名（省くと {}）\n\
         --count     磨く本数。1から6。省くと3\n\
         \n\
         磨いた台本: <work>/shelf/kobo_<時刻>_<番号>.txt\n\
         新しいお題: <work>/topics.txt の末尾（今ある行は残します）",
        DEFAULT_LLM_MODEL
    );
}
