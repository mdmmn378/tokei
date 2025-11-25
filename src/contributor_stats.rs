use std::collections::HashMap;
use std::path::Path;
use git2::{Repository, BlameOptions};
use tokei::{Config, LanguageType, Languages, CodeStats, find_char_boundary};

#[derive(Debug, Clone)]
pub struct ContributorStats {
    pub name: String,
    pub email: String,
    pub total_lines: usize,
    pub code: usize,
    pub comments: usize,
    pub blanks: usize,
    pub by_language: HashMap<LanguageType, CodeStats>,
}

pub fn get_contributor_stats(
    paths: &[&str],
    ignored: &[&str],
    config: &Config,
    by_language: bool,
) -> Result<Vec<ContributorStats>, Box<dyn std::error::Error>> {
    let repo = Repository::discover(".")?;
    let mut languages = Languages::new();
    languages.get_statistics(paths, ignored, config);

    let mut contributor_map: HashMap<String, ContributorStats> = HashMap::new();

    for (lang_type, lang) in &languages {
        for report in &lang.reports {
            if let Err(e) = process_file(&repo, &report.name, *lang_type, &mut contributor_map, by_language) {
                let error_msg = e.to_string();
                if !error_msg.contains("does not exist in the given tree") 
                    && !error_msg.contains("NotFound") {
                    eprintln!("Warning: Failed to process {}: {}", report.name.display(), e);
                }
            }
        }
    }

    let mut contributors: Vec<ContributorStats> = contributor_map.into_values().collect();
    contributors.sort_by(|a, b| b.total_lines.cmp(&a.total_lines));
    Ok(contributors)
}

fn process_file(
    repo: &Repository,
    file_path: &Path,
    lang_type: LanguageType,
    contributor_map: &mut HashMap<String, ContributorStats>,
    by_language: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let workdir = repo.workdir().ok_or("Not a working directory")?;
    
    let full_path = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        workdir.join(file_path)
    };
    
    if !full_path.exists() {
        return Ok(());
    }

    let relative_path = match full_path.strip_prefix(workdir) {
        Ok(p) => p,
        Err(_) => {
            workdir.canonicalize()
                .ok()
                .and_then(|canon_workdir| full_path.strip_prefix(canon_workdir).ok())
                .unwrap_or(file_path)
        }
    };
    
    let mut opts = BlameOptions::new();
    opts.track_copies_same_file(true);
    opts.track_copies_any_commit_copies(true);
    
    let mut relative_path_str = relative_path.to_string_lossy().replace('\\', "/");
    if relative_path_str.starts_with("./") {
        relative_path_str = relative_path_str[2..].to_string();
    }
    
    let blob = match repo.blame_file(Path::new(&relative_path_str), Some(&mut opts)) {
        Ok(blob) => blob,
        Err(e) => {
            if e.code() == git2::ErrorCode::NotFound {
                return Ok(());
            }
            return Err(e.into());
        }
    };

    let file_content = std::fs::read_to_string(&full_path)?;
    let lines: Vec<&str> = file_content.lines().collect();

    for (line_num, line) in lines.iter().enumerate() {
        let line_num_1_indexed = line_num + 1;
        if let Some(hunk) = blob.get_line(line_num_1_indexed) {
            let signature = hunk.final_signature();
            let name = signature.name().unwrap_or("Unknown").to_string();
            let email = signature.email().unwrap_or("unknown@unknown").to_string();
            let key = format!("{} <{}>", name, email);

            let stats = contributor_map.entry(key.clone()).or_insert_with(|| {
                ContributorStats {
                    name: name.clone(),
                    email: email.clone(),
                    total_lines: 0,
                    code: 0,
                    comments: 0,
                    blanks: 0,
                    by_language: HashMap::new(),
                }
            });

            let trimmed = line.trim();
            if trimmed.is_empty() {
                stats.blanks += 1;
                stats.total_lines += 1;
                if by_language {
                    stats.by_language.entry(lang_type).or_default().blanks += 1;
                }
            } else if is_comment(trimmed, lang_type) {
                stats.comments += 1;
                stats.total_lines += 1;
                if by_language {
                    stats.by_language.entry(lang_type).or_default().comments += 1;
                }
            } else {
                stats.code += 1;
                stats.total_lines += 1;
                if by_language {
                    stats.by_language.entry(lang_type).or_default().code += 1;
                }
            }
        }
    }

    Ok(())
}

fn is_comment(trimmed: &str, lang_type: LanguageType) -> bool {
    let line_comments = lang_type.line_comments();
    for comment_prefix in line_comments {
        if trimmed.starts_with(comment_prefix) {
            return true;
        }
    }

    let multi_line_comments = lang_type.multi_line_comments();
    for (start, _end) in multi_line_comments {
        if trimmed.starts_with(start) {
            return true;
        }
        if trimmed.contains(start) {
            return true;
        }
    }

    false
}

pub fn print_contributor_stats(contributors: &[ContributorStats], by_language: bool) -> Result<(), Box<dyn std::error::Error>> {
    if by_language {
        print_by_language(contributors)?;
    } else {
        print_total(contributors)?;
    }
    Ok(())
}

fn print_total(contributors: &[ContributorStats]) -> Result<(), Box<dyn std::error::Error>> {
    use colored::Colorize;
    
    println!("{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".bright_white());
    println!("{:^20} {:>12} {:>12} {:>12} {:>12}", 
        "Contributor".bold(), 
        "Lines".bold(), 
        "Code".bold(), 
        "Comments".bold(), 
        "Blanks".bold()
    );
    println!("{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".bright_white());

    for contributor in contributors {
        let name = if contributor.name.len() > 20 {
            let boundary = find_char_boundary(&contributor.name, 17);
            &contributor.name[..boundary]
        } else {
            &contributor.name
        };
        println!("{:20} {:>12} {:>12} {:>12} {:>12}",
            name,
            contributor.total_lines,
            contributor.code,
            contributor.comments,
            contributor.blanks
        );
    }

    let total_lines: usize = contributors.iter().map(|c| c.total_lines).sum();
    let total_code: usize = contributors.iter().map(|c| c.code).sum();
    let total_comments: usize = contributors.iter().map(|c| c.comments).sum();
    let total_blanks: usize = contributors.iter().map(|c| c.blanks).sum();

    println!("{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".bright_white());
    println!("{:20} {:>12} {:>12} {:>12} {:>12}",
        "Total".bold(),
        total_lines,
        total_code,
        total_comments,
        total_blanks
    );
    println!("{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".bright_white());

    Ok(())
}

fn print_by_language(contributors: &[ContributorStats]) -> Result<(), Box<dyn std::error::Error>> {
    use colored::Colorize;
    
    for contributor in contributors {
        if contributor.by_language.is_empty() {
            continue;
        }

        println!("{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".bright_white());
        println!("{}", format!("{} <{}>", contributor.name, contributor.email).bold());
        println!("{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".bright_white());
        println!("{:^20} {:>12} {:>12} {:>12} {:>12}",
            "Language".bold(),
            "Lines".bold(),
            "Code".bold(),
            "Comments".bold(),
            "Blanks".bold()
        );
        println!("{}", "───────────────────────────────────────────────────────────────────────────────".bright_white());

        let mut lang_stats: Vec<_> = contributor.by_language.iter().collect();
        lang_stats.sort_by(|a, b| {
            let a_total = a.1.lines();
            let b_total = b.1.lines();
            b_total.cmp(&a_total)
        });

        for (lang_type, stats) in lang_stats {
            println!("{:20} {:>12} {:>12} {:>12} {:>12}",
                lang_type.name(),
                stats.lines(),
                stats.code,
                stats.comments,
                stats.blanks
            );
        }

        println!("{}", "───────────────────────────────────────────────────────────────────────────────".bright_white());
        println!("{:20} {:>12} {:>12} {:>12} {:>12}",
            "Total".bold(),
            contributor.total_lines,
            contributor.code,
            contributor.comments,
            contributor.blanks
        );
        println!();
    }

    Ok(())
}

