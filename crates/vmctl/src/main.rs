use std::io::Write;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

mod exec;
mod output;

use clankerd_commands::results::*;
use clankerd_commands::*;
use libclankerd::{Engine, Error, ErrorKind, MachineHandle};

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("--internal-fake-guest") {
        return match libclankerd::run_internal_fake_guest(&argv[2..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("clankerd-fake-guest: {e}");
                ExitCode::from(2)
            }
        };
    }
    let (engine, command, output) = match parse_invocation(std::env::args_os().collect()) {
        Ok(Invocation::Execute {
            engine,
            command,
            output,
        }) => (*engine, command, output),
        Ok(Invocation::Describe(contract)) => {
            output::json(&contract);
            return ExitCode::SUCCESS;
        }
        Err(error) => error.exit(),
    };
    let image_pull = matches!(command, Command::Image(OciImageCommand::Pull { .. }));
    match run(engine, command, output) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            output::diagnostic(output, &Diagnostic::operation(None, &e));
            if output == Output::Json {
                if image_pull {
                    output::json(&serde_json::Value::Null);
                } else {
                    output::json(&serde_json::json!([]));
                }
            }
            ExitCode::from(1)
        }
    }
}

static INTERRUPTS: AtomicUsize = AtomicUsize::new(0);

extern "C" fn on_interrupt(_: libc::c_int) {
    INTERRUPTS.fetch_add(1, Ordering::Relaxed);
}

fn install_interrupt_handler() -> Result<(), Error> {
    let previous = unsafe {
        libc::signal(
            libc::SIGINT,
            on_interrupt as *const () as libc::sighandler_t,
        )
    };
    if previous == libc::SIG_ERR {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

fn run_foreground(machine: MachineHandle, tty: bool, interactive: bool) -> Result<u8, Error> {
    let _raw = if tty && interactive {
        exec::RawMode::enter(true).ok()
    } else {
        None
    };
    let (completed, result) = mpsc::channel();
    let running = machine.clone();
    thread::spawn(move || {
        let status = running
            .start_attached(if tty { exec::window_size() } else { None })
            .and_then(|streams| {
                let resize = streams.resizer();
                exec::drive(streams, tty, move |rows, cols| {
                    let _ = resize(rows, cols);
                })
            });
        let _ = running.stop(Duration::from_secs(10));
        let _ = completed.send(status);
    });

    let mut forwarded = false;
    loop {
        let status = result.recv_timeout(Duration::from_millis(20));
        let interrupts = INTERRUPTS.load(Ordering::Relaxed);
        if interrupts >= 2 {
            remove_foreground(&machine, true);
            return Ok(128 + libc::SIGINT as u8);
        }
        match status {
            Ok(status) => {
                remove_foreground(&machine, false);
                return Ok(status?.exit_code as u8);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                remove_foreground(&machine, true);
                return Err(Error::unavailable("foreground run ended without a result"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if interrupts == 1 && !forwarded {
            forwarded = true;
            let running = machine.clone();
            thread::spawn(move || {
                while INTERRUPTS.load(Ordering::Relaxed) == 1 {
                    match running.kill(libc::SIGINT) {
                        Err(error)
                            if matches!(
                                error.kind(),
                                ErrorKind::Conflict | ErrorKind::Unavailable
                            ) =>
                        {
                            thread::sleep(Duration::from_millis(20));
                        }
                        _ => break,
                    }
                }
            });
        }
    }
}

fn remove_foreground(machine: &MachineHandle, force: bool) {
    let removal = machine.remove(force).or_else(|error| {
        if force || error.kind() == ErrorKind::NotFound {
            Err(error)
        } else {
            machine.remove(true)
        }
    });
    if let Err(error) = removal
        && error.kind() != ErrorKind::NotFound
    {
        let _ = writeln!(
            std::io::stderr(),
            "Error: {}: cleanup: {error}",
            machine.id()
        );
    }
}

fn run(options: EngineOptions, command: Command, output: Output) -> Result<u8, Error> {
    if let Command::Helper(helper) = command {
        return match helper {
            clankerd_commands::HelperCommand::Install => {
                clankerd_commands::helper::install(&options)?;
                Ok(0)
            }
            clankerd_commands::HelperCommand::Uninstall => {
                clankerd_commands::helper::uninstall()?;
                Ok(0)
            }
            clankerd_commands::HelperCommand::Status { .. } => {
                let status = clankerd_commands::helper::status()?;
                if output == Output::Json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&status).expect("serialize helper status")
                    );
                } else {
                    println!(
                        "installed: {}\nrunning: {}\ninstalled_version: {}\nversion: {}\nmatches: {}",
                        status.installed,
                        status.running,
                        status
                            .installed_version
                            .as_deref()
                            .unwrap_or("(not installed)"),
                        status.version,
                        status.matches
                    );
                }
                Ok(0)
            }
        };
    }
    let engine = Engine::new(options.config(matches!(command, Command::Image(_)))?)?;
    match command {
        Command::Machine(machine) => match *machine {
            MachineCommand::Exec(args) => exec::run(&engine, args),
            MachineCommand::Run(args) if !args.detach => {
                let tty = args.create.tty;
                if tty && !exec::is_tty(libc::STDIN_FILENO) {
                    return Err(Error::invalid_parameter("the input device is not a TTY"));
                }
                install_interrupt_handler()?;
                let interactive = args.create.interactive;
                run_foreground(create(&engine, args.create)?, tty, interactive)
            }
            command => output::render(
                output,
                execute(&engine, Command::Machine(Box::new(command)))?,
            ),
        },
        command => output::render(output, execute(&engine, command)?),
    }
}
