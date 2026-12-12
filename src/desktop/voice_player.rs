//! Plays a sample line of an in-game voice, on a thread of its own that owns the audio
//! output. The game's voice lines are indexed the first time one is asked for.

use std::{
    io::Cursor,
    sync::{Arc, mpsc},
};

use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink};
use rpfm_lib::files::pack::Pack;

use crate::game::{
    raw,
    voice_lines::{VoiceLines, wem_path},
};

/// What became of a request: `Err` says why nothing played.
pub(super) type Played = Result<(), String>;

struct Request {
    voice: String,
    reply: async_channel::Sender<Played>,
}

pub(super) struct VoicePlayer {
    requests: mpsc::Sender<Request>,
}

impl VoicePlayer {
    pub(super) fn new(pack: Arc<Pack>) -> Self {
        let (requests, receive) = mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("voice-player".into())
            .spawn(move || Speaker::new(pack).run(&receive))
            .expect("start the voice player");
        Self { requests }
    }

    /// Stops any line playing and plays one of `voice`'s, at random.
    pub(super) fn play(&self, voice: &str) -> async_channel::Receiver<Played> {
        let (reply, result) = async_channel::bounded(1);
        let request = Request {
            voice: voice.into(),
            reply,
        };
        if let Err(mpsc::SendError(request)) = self.requests.send(request) {
            let _ = request
                .reply
                .try_send(Err("The voice player has stopped.".into()));
        }
        result
    }
}

struct Speaker {
    pack: Arc<Pack>,
    lines: Option<Result<VoiceLines, String>>,
    output: Option<OutputStream>,
    sink: Option<Sink>,
    last: Option<u32>,
}

impl Speaker {
    fn new(pack: Arc<Pack>) -> Self {
        Self {
            pack,
            lines: None,
            output: None,
            sink: None,
            last: None,
        }
    }

    fn run(mut self, requests: &mpsc::Receiver<Request>) {
        while let Ok(mut request) = requests.recv() {
            // Only the latest of several quick choices plays.
            while let Ok(newer) = requests.try_recv() {
                let _ = request.reply.try_send(Ok(()));
                request = newer;
            }
            let played = self.play(&request.voice);
            let _ = request.reply.try_send(played);
        }
    }

    fn play(&mut self, voice: &str) -> Played {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        let lines = self
            .lines
            .get_or_insert_with(|| {
                VoiceLines::read(&self.pack).map_err(|error| format!("{error:#}"))
            })
            .as_ref()
            .map_err(Clone::clone)?
            .lines(voice);
        let choices: Vec<u32> = if lines.len() > 1 {
            lines
                .into_iter()
                .filter(|id| Some(*id) != self.last)
                .collect()
        } else {
            lines
        };
        if choices.is_empty() {
            return Err("The game has no English lines for this voice.".into());
        }
        let line = choices[fastrand::usize(..choices.len())];
        self.last = Some(line);
        let ogg = ogg(&raw(&self.pack, &wem_path(line)).map_err(|error| format!("{error:#}"))?)?;
        let decoder = Decoder::new(Cursor::new(ogg))
            .map_err(|error| format!("Could not decode the voice line: {error}"))?;
        if self.output.is_none() {
            let mut output = OutputStreamBuilder::open_default_stream()
                .map_err(|error| format!("Could not open the audio output: {error}"))?;
            output.log_on_drop(false);
            self.output = Some(output);
        }
        let output = self.output.as_ref().expect("audio output opened above");
        let sink = Sink::connect_new(output.mixer());
        sink.append(decoder);
        self.sink = Some(sink);
        Ok(())
    }
}

/// Rebuilds a Wwise Vorbis line as Ogg Vorbis. Three Kingdoms packs its lines with the
/// aoTuV codebooks; the standard ones are the fallback.
fn ogg(wem: &[u8]) -> Result<Vec<u8>, String> {
    let mut failure = String::new();
    for codebooks in [
        ww2ogg::CodebookLibrary::aotuv_codebooks(),
        ww2ogg::CodebookLibrary::default_codebooks(),
    ] {
        let mut ogg = Vec::new();
        let converted = codebooks
            .and_then(|codebooks| ww2ogg::WwiseRiffVorbis::new(Cursor::new(wem), codebooks))
            .and_then(|mut converter| converter.generate_ogg(&mut ogg))
            .and_then(|()| ww2ogg::validate(&ogg));
        match converted {
            Ok(()) => return Ok(ogg),
            Err(error) => failure = error.to_string(),
        }
    }
    Err(format!("Could not read the voice line: {failure}"))
}
