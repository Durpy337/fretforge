//! Original CC0-1.0 modern GPIF variants of Harbor Signal.
use std::io::{Cursor, Write};

use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub const SCORE: &str = "Content/score.gpif";
pub const AUDIO: &str = "Content/Assets/test.wav";

pub fn archive(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(method);
    for &(path, data) in entries {
        zip.start_file(path, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub fn study(xml: &str, version: &str, major: u8) -> String {
    let mut xml = xml
        .replace(
            "<GPIF>",
            &format!("<GPIF><GPVersion>{version}</GPVersion><Encoding><EncodingDescription>GP{major}</EncodingDescription></Encoding>"),
        )
        .replace("<Properties><Property name=\"Tuning\">", "<Staves><Staff><Properties><Property name=\"Tuning\">")
        .replace("<Number>24</Number></Property></Properties>", "<Number>24</Number></Property></Properties></Staff></Staves>");
    for (name, program) in [
        ("Six", 30),
        ("Seven", 27),
        ("Eight", 30),
        ("Bass", 33),
        ("Drums", 0),
        ("Keys", 0),
    ] {
        let channel = if name == "Drums" { 9 } else { 0 };
        let table = if name == "Drums" {
            "Percussion"
        } else {
            "Instrument"
        };
        let kind = match name {
            "Bass" => "electricBass",
            "Drums" => "drumKit",
            "Keys" => "acousticPiano",
            _ => "electricGuitar",
        };
        let kit = if name == "Drums" {
            "<Elements><Element><Articulations><Articulation><OutputMidiNumber>35</OutputMidiNumber></Articulation></Articulations></Element></Elements>"
        } else {
            ""
        };
        let initial_sound = if name == "Six" {
            "<Sound><Name>Clean</Name><Path>GM/clean</Path><Role>Factory</Role><MIDI><Program>27</Program><MSB>0</MSB><LSB>0</LSB></MIDI></Sound>"
        } else {
            ""
        };
        let automation = if name == "Six" {
            "<Automations><Automation><Type>Sound</Type><Bar>0</Bar><Position>0</Position><Value><![CDATA[GM/test;Six;Factory]]></Value></Automation><Automation><Type>SustainPedal</Type><Bar>1</Bar><Position>0.5</Position><Value>1</Value></Automation></Automations><Transpose><Chromatic>0</Chromatic><Octave>-1</Octave></Transpose>"
        } else {
            ""
        };
        xml = xml.replace(
            &format!("<Name>{name}</Name><Instrument ref=\"{name}\"/><GeneralMidi table=\"{table}\"><Program>{program}</Program><PrimaryChannel>{channel}</PrimaryChannel></GeneralMidi>"),
            &format!("<Name>{name}</Name><InstrumentSet><Name>{name}</Name><Type>{kind}</Type>{kit}</InstrumentSet><MidiConnection><PrimaryChannel>{channel}</PrimaryChannel></MidiConnection><Sounds>{initial_sound}<Sound><Name>{name}</Name><Path>GM/test</Path><Role>Factory</Role><MIDI><Program>{program}</Program><MSB>0</MSB><LSB>{}</LSB></MIDI></Sound></Sounds>{automation}", u8::from(name == "Six")),
        );
    }
    xml.replace(
        r#"<Note id="133"><Properties><Property name="Element"><Element>0</Element></Property><Property name="Variation"><Variation>0</Variation></Property></Properties></Note>"#,
        r#"<Note id="133"><InstrumentArticulation>0</InstrumentArticulation><Properties/></Note>"#,
    )
    .replace(
        r#"<Note id="135"><Properties><Property name="Midi"><Number>60</Number></Property></Properties></Note>"#,
        r#"<Note id="135"><Properties><Property name="ConcertPitch"><Pitch><Step>C</Step><Accidental/><Octave>5</Octave></Pitch></Property></Properties></Note>"#,
    )
}

pub fn gp7(xml: &str) -> Vec<u8> {
    let xml = study(xml, "7.5.0", 7);
    archive(
        &[("VERSION", b"7.0"), (SCORE, xml.as_bytes())],
        CompressionMethod::Deflated,
    )
}

pub fn gp8(xml: &str) -> Vec<u8> {
    let xml = study(xml, "8.1.3", 8)
        .replace("</MasterTrack>", &format!(
            "</MasterTrack><BackingTrack><Enabled>true</Enabled><Source>Local</Source><AssetId>deck</AssetId><FramePadding>200</FramePadding></BackingTrack><Assets><Asset id=\"deck\"><EmbeddedFilePath>{AUDIO}</EmbeddedFilePath></Asset></Assets>",
        ))
        .replacen("</Automations></MasterTrack>", r#"<Automation><Type>SyncPoint</Type><Bar>0</Bar><Position>0.25</Position><Value><BarIndex>1</BarIndex><BarOccurrence>1</BarOccurrence><ModifiedTempo>150</ModifiedTempo><OriginalTempo>152</OriginalTempo><FrameOffset>44100</FrameOffset></Value></Automation></Automations></MasterTrack>"#, 1);
    // Deliberately opaque bytes verify that importing the score never opens the audio.
    archive(
        &[
            ("VERSION", b"7.0"),
            (SCORE, xml.as_bytes()),
            (AUDIO, b"opaque fixture audio"),
        ],
        CompressionMethod::Stored,
    )
}
