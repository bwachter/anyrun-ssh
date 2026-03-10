use abi_stable::std_types::{ROption, RString, RVec};
use anyrun_plugin::*;
use serde::Deserialize;
use simple_home_dir::expand_tilde;
use std::fs::File;
use std::io::{self, BufRead};
use std::path::Path;
use std::{fs, process::Command};

#[derive(Deserialize)]
pub struct Config {
    config_file: Option<String>,
    known_hosts_file: Option<String>,
    terminal_command: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            config_file: Some("~/.ssh/config".to_owned()),
            known_hosts_file: Some("~/.ssh/known_hosts".to_owned()),
            terminal_command: Some("xterm -e".to_owned()),
        }
    }
}

#[derive(Clone)]
pub struct HostEntry {
    pub host: String,
    pub hostname: String,
    pub port: Option<String>,
    pub user: Option<String>,
    pub proxy_command: Option<String>,
}

pub struct State {
    config: Config,
    entries: Vec<HostEntry>,
}

// Helper function to read lines from file
fn read_lines<P>(filename: P) -> io::Result<io::Lines<io::BufReader<File>>>
where
    P: AsRef<Path>,
{
    let file = File::open(filename)?;
    Ok(io::BufReader::new(file).lines())
}

// Parsing SSH configuration - simple approach for now
fn parse_ssh_config(config_file: &str) -> Vec<HostEntry> {
    let mut entries = Vec::new();

    if let Ok(lines) = read_lines(config_file) {
        let mut current_host = None;
        let mut current_entry = HostEntry {
            host: String::new(),
            hostname: String::new(),
            port: None,
            user: None,
            proxy_command: None,
        };

        for line in lines {
            if let Ok(line_content) = line {
                let line_content = line_content.trim();

                // Skip empty lines and comments
                if line_content.is_empty() || line_content.starts_with('#') {
                    continue;
                }

                // Check for Host directive
                if line_content.starts_with("Host ") {
                    // Save the previous entry if it exists
                    if let Some(host) = current_host.take() {
                        current_entry.host = host;
                        entries.push(current_entry.clone());
                    }

                    // New host entry
                    let host_line = line_content[4..].trim();
                    let hosts: Vec<&str> = host_line.split_whitespace().collect();
                    if !hosts.is_empty() {
                        current_host = Some(hosts[0].to_string());
                        current_entry = HostEntry {
                            host: String::new(),
                            hostname: String::new(),
                            port: None,
                            user: None,
                            proxy_command: None,
                        };
                    }
                }
                // Process other directives
                else if let Some((key, value)) = line_content.split_once(' ') {
                    match key {
                        "Hostname" => {
                            current_entry.hostname = value.trim().to_string();
                        }
                        "Port" => {
                            current_entry.port = Some(value.trim().to_string());
                        }
                        "User" => {
                            current_entry.user = Some(value.trim().to_string());
                        }
                        "ProxyCommand" => {
                            current_entry.proxy_command = Some(value.trim().to_string());
                        }
                        _ => {}
                    }
                }
            }
        }

        // Save the last host entry if it exists
        if let Some(host) = current_host.take() {
            current_entry.host = host;
            entries.push(current_entry);
        }
    }

    entries
}

// Parsing known_hosts file to extract hosts
fn parse_known_hosts(known_hosts_file: &str) -> Vec<HostEntry> {
    let mut entries = Vec::new();

    if let Ok(lines) = read_lines(known_hosts_file) {
        for line in lines {
            if let Ok(line_content) = line {
                let line_content = line_content.trim();

                // Skip empty lines and comments
                if line_content.is_empty() || line_content.starts_with('#') {
                    continue;
                }

                let split: Vec<&str> = line_content.split(' ').collect();
                if split.is_empty() {
                    continue;
                }

                let hosts_data = split[0];
                // Parse host names, handling potential brackets like [host]:port
                let hosts: Vec<&str> = hosts_data.split(',').collect();

                for host in hosts {
                    // Handle bracketed IPv6 addresses like [::1]:22
                    let host = if host.starts_with('[') && host.contains(']') {
                        // Find the first bracket and extract host part
                        let bracket_end = host.find(']').unwrap();
                        let host_part = &host[1..bracket_end];
                        host_part
                    } else {
                        host
                    };

                    // Check if host contains port (after colon but not inside [])
                    let (hostname, port) = if let Some(colon_pos) = host.find(':') {
                        // If colon is not in brackets, that would be the port
                        // This is a simple heuristic - real implementation would need better parsing
                        if !host[..colon_pos].contains('[') && !host[colon_pos + 1..].contains(']')
                        {
                            let port_str = &host[colon_pos + 1..];
                            let hostname = &host[..colon_pos];
                            (hostname, Some(port_str.to_string()))
                        } else {
                            (host, None)
                        }
                    } else {
                        (host, None)
                    };

                    // If we have a non-empty hostname, create an entry
                    if !hostname.is_empty() {
                        entries.push(HostEntry {
                            host: hostname.to_string(),
                            hostname: hostname.to_string(),
                            port,
                            user: None,
                            proxy_command: None,
                        });
                    }
                }
            }
        }
    }

    entries
}

#[init]
fn init(config_dir: RString) -> State {
    let config: Config = match fs::read_to_string(format!("{}/ssh.ron", config_dir)) {
        Ok(content) => ron::from_str(&content).unwrap_or_else(|why| {
            eprintln!("Error parsing ssh plugin config: {}", why);
            Config::default()
        }),
        Err(why) => {
            eprintln!("Error reading ssh plugin config: {}", why);
            Config::default()
        }
    };

    let mut entries = Vec::new();

    let known_hosts_file =
        expand_tilde(config.known_hosts_file.as_deref().unwrap()).unwrap_or_default();
    let known_hosts_file_str = known_hosts_file.to_string_lossy();
    entries.extend(parse_known_hosts(&known_hosts_file_str));

    let config_file = expand_tilde(config.config_file.as_deref().unwrap()).unwrap_or_default();
    let config_file_str = config_file.to_string_lossy();
    entries.extend(parse_ssh_config(&config_file_str));

    State { config, entries }
}

#[info]
fn info() -> PluginInfo {
    PluginInfo {
        name: "SSH".into(),
        icon: "network-workgroup".into(), // Icon from the icon theme
    }
}

#[get_matches]
fn get_matches(input: RString, state: &State) -> RVec<Match> {
    // Ensure input isn't empty or invalid
    if input.as_str().is_empty() {
        return RVec::new();
    }

    let mut matches = Vec::new();
    let input_str = input.as_str();

    // If input contains @, try to parse user@host pattern
    if input_str.contains('@') {
        let parts: Vec<&str> = input_str.split('@').collect();
        if parts.len() >= 2 {
            // For user@host, we allow it as a valid direct SSH connection
            matches.push(Match {
                title: input_str.into(),
                icon: ROption::RSome("network-workgroup".into()),
                use_pango: false,
                description: ROption::RSome("SSH Connection".into()),
                id: ROption::RNone,
            });
            return matches.into();
        }
    }

    // Allow user to type a host directly
    if !input_str.is_empty() && !input_str.contains('*') {
        // Check if it might be a valid SSH target (no wildcards allowed)
        matches.push(Match {
            title: input_str.into(),
            icon: ROption::RSome("network-workgroup".into()),
            use_pango: false,
            description: ROption::RSome("Direct SSH connection".into()),
            id: ROption::RNone,
        });
    }

    // Add matching entries from known_hosts and config files
    for entry in &state.entries {
        // Check both host name and hostname fields
        if entry
            .host
            .to_lowercase()
            .starts_with(input_str.to_lowercase().as_str())
        {
            let display = if let Some(user) = &entry.user {
                format!("{}@{}", user, entry.host)
            } else {
                entry.host.clone()
            };

            matches.push(Match {
                title: display.into(),
                icon: ROption::RSome("network-workgroup".into()),
                use_pango: false,
                description: ROption::RSome("SSH Connection".into()),
                id: ROption::RNone,
            });
        }
    }

    matches.into()
}

#[handler]
fn handler(selection: Match, state: &State) -> HandleResult {
    // Handle the selected match and return how anyrun should proceed
    let title = selection.title.as_str();

    // Get the terminal command from config, fallback to default if not set
    let terminal_cmd = state
        .config
        .terminal_command
        .as_deref()
        .unwrap_or("xterm -e");

    // Create the command string
    let shell_command = if title.contains('@') {
        format!("{} ssh {}", terminal_cmd, title)
    } else {
        format!("{} ssh {}", terminal_cmd, title)
    };

    // Execute the command
    Command::new("sh")
        .arg("-c")
        .arg(&shell_command)
        .spawn()
        .expect("Failed to start SSH connection in terminal");

    HandleResult::Close
}
