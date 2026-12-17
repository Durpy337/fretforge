//! Original CC0-1.0 GPIF score. The table order deliberately differs from the score order.
use std::fmt::Write;

pub fn study() -> String {
    let mut xml = String::from(
        r#"<GPIF><GPRevision>12024</GPRevision>
<Score><Title>Harbor Signal</Title><Artist>FretForge</Artist><Words>Ada</Words><Music>Riley</Music><Tabber>Sam</Tabber><Album>Original studies</Album></Score>
<MasterTrack><Tracks>7 12 50 81 3 19</Tracks><Automations>
<Automation><Type>Tempo</Type><Bar>0</Bar><Position>0</Position><Value>152 2</Value></Automation>
<Automation><Type>Tempo</Type><Bar>1</Bar><Position>0.5</Position><Value>100 3</Value></Automation>
</Automations></MasterTrack><Tracks>"#,
    );
    for (id, name, program, pitches, capo) in [
        (19, "Keys", 0, "", 0),
        (3, "Drums", 0, "", 0),
        (81, "Bass", 33, "28 33 38 43", 0),
        (50, "Eight", 30, "28 35 40 45 50 55 59 64", 0),
        (12, "Seven", 27, "35 40 45 50 54 59 64", 0),
        (7, "Six", 30, "40 45 50 55 59 64", 2),
    ] {
        let percussion = if id == 3 { "Percussion" } else { "Instrument" };
        write!(xml, r#"<Track id="{id}"><Name>{name}</Name><Instrument ref="{name}"/><GeneralMidi table="{percussion}"><Program>{program}</Program><PrimaryChannel>{}</PrimaryChannel></GeneralMidi>"#, if id == 3 { 9 } else { 0 }).unwrap();
        if !pitches.is_empty() {
            write!(xml, r#"<Properties><Property name="Tuning"><Pitches>{pitches}</Pitches></Property><Property name="CapoFret"><Fret>{capo}</Fret></Property><Property name="FretCount"><Number>24</Number></Property></Properties>"#).unwrap();
        }
        if id == 7 {
            xml.push_str("<RSE><ChannelStrip><Parameters>0 0 0 0 0 0 0 0 0 0 0 0.25 0.70</Parameters></ChannelStrip></RSE>");
        }
        xml.push_str("</Track>");
    }
    xml.push_str(r#"</Tracks><MasterBars>
<MasterBar><Time>4/4</Time><Section><Text>Harbor</Text></Section><Repeat start="true"/><Bars>108 103 104 105 106 107</Bars></MasterBar>
<MasterBar><Time>6/8</Time><Repeat end="true" count="2"/><AlternateEndings>1</AlternateEndings><Bars>109 -1 -1 -1 -1 -1</Bars></MasterBar>
</MasterBars><Bars>
<Bar id="109"><Voices>91 96</Voices></Bar><Bar id="107"><Voices>97</Voices></Bar><Bar id="106"><Voices>95</Voices></Bar>
<Bar id="105"><Voices>94</Voices></Bar><Bar id="104"><Voices>93</Voices></Bar><Bar id="103"><Voices>92</Voices></Bar><Bar id="108"><Voices>90 98</Voices></Bar>
</Bars><Voices>
<Voice id="90"><Beats>10 11 12 13 14</Beats></Voice><Voice id="91"><Beats>20 21 22 23 24 25 26 27 28</Beats></Voice>
<Voice id="92"><Beats>30</Beats></Voice><Voice id="93"><Beats>31</Beats></Voice><Voice id="94"><Beats>32</Beats></Voice><Voice id="95"><Beats>33</Beats></Voice>
<Voice id="96"><Beats>34 34 34 34 34 34 34</Beats></Voice><Voice id="97"><Beats>35</Beats></Voice><Voice id="98"><Beats>36</Beats></Voice>
</Voices><Beats>"#);
    for (id, rhythm, notes, tags) in [
        (36, 60, "136", ""),
        (35, 60, "135", ""),
        (34, 66, "134", ""),
        (33, 60, "133 137", ""),
        (32, 60, "132", ""),
        (31, 60, "131", ""),
        (30, 60, "130", ""),
        (28, 61, "", ""),
        (27, 65, "127", ""),
        (26, 65, "126", ""),
        (25, 65, "125", ""),
        (24, 61, "124", ""),
        (23, 64, "123", "<GraceNotes>OnBeat</GraceNotes>"),
        (22, 61, "122", ""),
        (
            21,
            64,
            "121",
            "<GraceNotes>OnBeat</GraceNotes><Dynamic>MF</Dynamic>",
        ),
        (20, 61, "120", ""),
        (14, 62, "114", ""),
        (13, 61, "", ""),
        (12, 60, "112", ""),
        (
            11,
            64,
            "111",
            "<GraceNotes>BeforeBeat</GraceNotes><Dynamic>FF</Dynamic>",
        ),
        (10, 60, "110 115", "<Dynamic>F</Dynamic>"),
    ] {
        write!(
            xml,
            r#"<Beat id="{id}">{tags}<Rhythm ref="{rhythm}"/><Notes>{notes}</Notes></Beat>"#
        )
        .unwrap();
    }
    xml.push_str("</Beats><Notes>");
    for (id, string, fret, extra, tags) in [
        (136, 3, 0, "", ""),
        (134, 4, 3, "", ""),
        (132, 0, 0, "", ""),
        (131, 0, 0, "", ""),
        (130, 0, 2, "", ""),
        (127, 2, 4, "", ""),
        (126, 2, 3, "", ""),
        (125, 2, 2, "", ""),
        (124, 0, 9, "", ""),
        (
            123,
            0,
            11,
            r#"<Property name="Slide"><Flags>18</Flags></Property>"#,
            "",
        ),
        (122, 0, 11, "", ""),
        (
            121,
            0,
            9,
            r#"<Property name="Bended"><Enable/></Property><Property name="BendMiddleValue"><Float>25</Float></Property><Property name="BendMiddleOffset1"><Float>50</Float></Property><Property name="BendDestinationValue"><Float>100</Float></Property><Property name="HopoOrigin"><Enable/></Property>"#,
            "<Velocity>92</Velocity>",
        ),
        (120, 1, 2, "", r#"<Tie destination="true"/>"#),
        (115, 5, 9, "", "<Vibrato>Slight</Vibrato>"),
        (114, 1, 2, "", r#"<Tie origin="true"/>"#),
        (
            112,
            0,
            7,
            r#"<Property name="HopoDestination"><Enable/></Property>"#,
            "",
        ),
        (
            111,
            0,
            5,
            r#"<Property name="HopoOrigin"><Enable/></Property>"#,
            "<Velocity>105</Velocity>",
        ),
        (
            110,
            0,
            3,
            r#"<Property name="PalmMuted"><Enable/></Property>"#,
            "<Accent>9</Accent>",
        ),
    ] {
        write!(xml, r#"<Note id="{id}">{tags}<Properties><Property name="String"><String>{string}</String></Property><Property name="Fret"><Fret>{fret}</Fret></Property>{extra}</Properties></Note>"#).unwrap();
    }
    xml.push_str(r#"<Note id="135"><Properties><Property name="Midi"><Number>60</Number></Property></Properties></Note>
<Note id="133"><Properties><Property name="Element"><Element>0</Element></Property><Property name="Variation"><Variation>0</Variation></Property></Properties></Note>
<Note id="137"><Properties><Property name="Midi"><Number>38</Number></Property></Properties></Note>
</Notes><Rhythms>
<Rhythm id="60"><NoteValue>Quarter</NoteValue></Rhythm><Rhythm id="61"><NoteValue>Eighth</NoteValue></Rhythm>
<Rhythm id="62"><NoteValue>Quarter</NoteValue><AugmentationDot count="1"/></Rhythm><Rhythm id="64"><NoteValue>128th</NoteValue></Rhythm>
<Rhythm id="65"><NoteValue>Eighth</NoteValue><PrimaryTuplet num="3" den="2"/></Rhythm>
<Rhythm id="66"><NoteValue>Eighth</NoteValue><PrimaryTuplet num="7" den="4"/></Rhythm>
</Rhythms></GPIF>"#);
    xml
}

pub fn bcfs(xml: &str) -> Vec<u8> {
    guitarpro::io::gpx::pack_bcfs_files(&[
        ("score.gpif", xml.as_bytes()),
        ("test.txt", b"Original test metadata"),
    ])
    .unwrap()
}

/// A literal-only encoder independent of guitarpro's compression algorithm.
pub fn bcfz_literals(disk: &[u8]) -> Vec<u8> {
    let mut output = b"BCFZ".to_vec();
    output.extend_from_slice(&(disk.len() as u32).to_le_bytes());
    let mut bits = 0;
    let mut bit = |value| {
        if bits % 8 == 0 {
            output.push(0);
        }
        *output.last_mut().unwrap() |= value << (7 - bits % 8);
        bits += 1;
    };
    for chunk in disk.chunks(3) {
        bit(0);
        bit((chunk.len() & 1) as u8);
        bit((chunk.len() >> 1) as u8);
        for value in chunk {
            for i in (0..8).rev() {
                bit((value >> i) & 1);
            }
        }
    }
    output
}
