use std::{
    io::{self, StdoutLock},
    time::Duration,
};

use anyhow::Context;
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    terminal::{disable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use telnet::{Event, Telnet};

use clap::Parser;

use iscpctrl::{IscpMsg, IscpOverEthernetPacket};
use tui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    widgets::{Block, Borders, List, ListItem, Widget},
    Frame,
};
use tui_textarea::{Input, Key, TextArea};

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// IP addres of the receiver
    #[arg(short, long)]
    address: String,
    /// Command for the receiver
    #[arg(short, long)]
    command: Option<IscpMsg>,
}

struct Terminal<'a> {
    terminal: tui::Terminal<CrosstermBackend<StdoutLock<'a>>>,
}

impl<'a> Terminal<'a> {
    fn new(mut stdout: StdoutLock) -> anyhow::Result<Terminal> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;

        let backend = CrosstermBackend::new(stdout);
        let terminal = tui::Terminal::new(backend)?;

        Ok(Terminal { terminal })
    }

    fn draw<F>(&mut self, func: F) -> anyhow::Result<()>
    where
        F: FnOnce(&mut Frame<CrosstermBackend<StdoutLock<'a>>>),
    {
        self.terminal.draw(func)?;
        Ok(())
    }
}

impl<'a> Drop for Terminal<'a> {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = crossterm::execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = self.terminal.show_cursor();
    }
}

struct CommunicationPanel {
    list: Vec<(String, bool)>,
}

impl CommunicationPanel {
    fn new() -> Self {
        CommunicationPanel { list: Vec::new() }
    }

    fn widget<'a>(&'a self) -> impl Widget + 'a {
        let list: Vec<_> = self
            .list
            .iter()
            .rev()
            .map(|(entry, valid)| {
                let style = if *valid {
                    if entry.starts_with("<") {
                        Style::default().fg(Color::DarkGray)
                    } else {
                        Style::default().fg(Color::Gray)
                    }
                } else {
                    Style::default().fg(Color::Red)
                };

                ListItem::new(&**entry).style(style)
            })
            .collect();

        List::new(list).block(
            Block::default()
                .borders(Borders::ALL)
                .title("ISCP Communication"),
        )
    }

    fn add_msg(&mut self, msg: String, valid: bool) {
        self.list.push((msg, valid))
    }
}

enum InputPanelState {
    Empty,
    Valid,
    Invalid,
}

struct InputPanel {
    textarea: TextArea<'static>,
    state: InputPanelState,
}

impl InputPanel {
    fn new() -> Self {
        let mut textarea = TextArea::default();
        textarea.set_cursor_line_style(Style::default());

        let mut panel = InputPanel {
            textarea,
            state: InputPanelState::Empty,
        };

        panel.update_state();

        panel
    }

    fn widget<'a>(&'a self) -> impl Widget + 'a {
        self.textarea.widget()
    }

    fn is_valid(&self) -> bool {
        matches!(self.state, InputPanelState::Valid)
    }

    fn update(&mut self, input: Input) {
        if self.textarea.input(input) {
            self.update_state()
        }
    }

    fn update_state(&mut self) {
        let content = &self.textarea.lines()[0];
        if content.is_empty() {
            self.textarea.set_style(Style::default());
            self.textarea
                .set_block(Block::default().borders(Borders::ALL).title("Input"));
            self.state = InputPanelState::Empty;
        } else if let Err(err) = content.parse::<IscpMsg>() {
            self.textarea
                .set_style(Style::default().fg(Color::LightRed));
            self.textarea.set_block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!("ERROR: {}", err)),
            );
            self.state = InputPanelState::Invalid;
        } else {
            self.textarea
                .set_style(Style::default().fg(Color::LightGreen));
            self.textarea
                .set_block(Block::default().borders(Borders::ALL).title("OK"));
            self.state = InputPanelState::Valid;
        }
    }

    fn take_content(&mut self) -> IscpMsg {
        let msg = self.textarea.lines()[0].parse::<IscpMsg>().unwrap();
        self.textarea = TextArea::default();
        self.textarea.set_cursor_line_style(Style::default());
        self.update_state();
        msg
    }
}

struct Application {
    communication_panel: CommunicationPanel,
    input_panel: InputPanel,
    layout: Layout,
}

impl Application {
    fn new() -> Self {
        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(3)]);

        Application {
            communication_panel: CommunicationPanel::new(),
            input_panel: InputPanel::new(),
            layout,
        }
    }

    fn render(&self, frame: &mut Frame<CrosstermBackend<StdoutLock>>) {
        let chunks = self.layout.split(frame.size());
        frame.render_widget(self.communication_panel.widget(), chunks[0]);
        frame.render_widget(self.input_panel.widget(), chunks[1]);
    }

    fn add_msg(&mut self, msg: String, valid: bool) {
        self.communication_panel.add_msg(msg, valid)
    }

    fn is_input_valid(&self) -> bool {
        self.input_panel.is_valid()
    }

    fn update_input(&mut self, input: Input) {
        self.input_panel.update(input)
    }

    fn take_input(&mut self) -> IscpMsg {
        self.input_panel.take_content()
    }
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    if let Some(command) = args.command {
        run_single_command(args.address, command)
    } else {
        run_interactive(args.address)
    }
}

fn run_single_command(address: String, command: IscpMsg) -> anyhow::Result<()> {
    let mut connection =
        Telnet::connect((address, 60128), 256).context("Failed to connect telnet session")?;

    let packet: IscpOverEthernetPacket = command.into();

    connection
        .write(&packet.encode())
        .context("Failed to send packet via telnet")?;

    Ok(())
}

fn run_interactive(address: String) -> anyhow::Result<()> {
    let mut connection =
        Telnet::connect((address, 60128), 256).context("Failed to connect telnet session")?;

    let stdout = io::stdout();
    let mut terminal = Terminal::new(stdout.lock())?;
    let mut application = Application::new();

    loop {
        terminal
            .draw(|frame| application.render(frame))
            .context("Failed to render frame")?;

        let mut idle = true;

        match connection
            .read_nonblocking()
            .context("Failed to read from telnet connection")?
        {
            Event::NoData => {}
            Event::Data(data) => {
                idle = false;

                let packet = IscpOverEthernetPacket::decode(&mut &*data);
                let valid = packet.validate();
                let msg = format!(">{packet}");

                application.add_msg(msg, valid)
            }
            _ => {
                idle = false;

                let msg = "ERROR: Unexpected event on telnet connection".to_string();
                application.add_msg(msg, false)
            }
        }

        let duration = if idle {
            Duration::from_millis(100)
        } else {
            Duration::ZERO
        };
        if crossterm::event::poll(duration).context("Failed to poll for crossterm event")? {
            match crossterm::event::read()
                .context("Failed to read crossterm event")?
                .into()
            {
                Input { key: Key::Esc, .. } => break,
                Input {
                    key: Key::Enter, ..
                } => {
                    if application.is_input_valid() {
                        let packet: IscpOverEthernetPacket = application.take_input().into();
                        connection
                            .write(&packet.encode())
                            .context("Failed to send packet via telnet")?;

                        let valid = packet.validate();
                        let msg = format!("<{packet}");

                        application.add_msg(msg, valid);
                    }
                }
                input => application.update_input(input),
            }
        }
    }

    Ok(())
}
