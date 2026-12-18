//! Original CC0-1.0 study with an anacrusis, adjacent endings and independent voices.
pub const STUDY: &str = r#"<GPIF><GPVersion>7.5.0</GPVersion>
<Score><Title>Beacon Timing Study</Title><Artist>FretForge</Artist></Score>
<MasterTrack><Tracks>0</Tracks><Anacrusis/><Automations>
<Automation><Type>Tempo</Type><Bar>0</Bar><Position>0</Position><Value>120 2</Value></Automation>
<Automation><Type>Tempo</Type><Bar>1</Bar><Position>0</Position><Value>90 2</Value></Automation>
</Automations></MasterTrack>
<Tracks><Track id="0"><Name>Lead</Name><Staves><Staff><Properties>
<Property name="Tuning"><Pitches>40 45 50 55 59 64</Pitches></Property>
<Property name="FretCount"><Fret>24</Fret></Property>
</Properties></Staff></Staves><Sounds><Sound><Name>Clean</Name><MIDI><Program>27</Program></MIDI></Sound></Sounds></Track></Tracks>
<MasterBars>
<MasterBar><Time>4/4</Time><Bars>0</Bars></MasterBar>
<MasterBar><Time>4/4</Time><Repeat start="true"/><Bars>1</Bars></MasterBar>
<MasterBar><Time>4/4</Time><AlternateEndings>1 2</AlternateEndings><Bars>2</Bars></MasterBar>
<MasterBar><Time>4/4</Time><Repeat end="true" count="3"/><AlternateEndings>1 2</AlternateEndings><Bars>3</Bars></MasterBar>
<MasterBar><Time>6/8</Time><AlternateEndings>3</AlternateEndings><Bars>4</Bars></MasterBar>
<MasterBar><Time>6/8</Time><Directions><Jump>DaCapo</Jump><Target>Fine</Target></Directions><Bars>5</Bars></MasterBar>
</MasterBars>
<Bars>
<Bar id="0"><Voices>0 1</Voices></Bar><Bar id="1"><Voices>2 1</Voices></Bar>
<Bar id="2"><Voices>3</Voices></Bar><Bar id="3"><Voices>4</Voices></Bar>
<Bar id="4"><Voices>5</Voices></Bar><Bar id="5"><Voices>6</Voices></Bar>
</Bars><Voices>
<Voice id="0"><Beats>0</Beats></Voice><Voice id="1"><Beats>1</Beats></Voice>
<Voice id="2"><Beats>2 3 4 5 6 7</Beats></Voice><Voice id="3"><Beats>8</Beats></Voice>
<Voice id="4"><Beats>9</Beats></Voice><Voice id="5"><Beats>10</Beats></Voice>
<Voice id="6"><Beats>11</Beats></Voice>
</Voices><Beats>
<Beat id="0"><Rhythm ref="0"/><Notes>0</Notes></Beat><Beat id="1"><Rhythm ref="1"/></Beat>
<Beat id="2"><Rhythm ref="2"/><Notes>1</Notes></Beat><Beat id="3"><Rhythm ref="2"/></Beat>
<Beat id="4"><Rhythm ref="2"/><Notes>2</Notes></Beat>
<Beat id="5"><Rhythm ref="0"/><Notes>3</Notes></Beat><Beat id="6"><Rhythm ref="0"/></Beat>
<Beat id="7"><Rhythm ref="0"/><Notes>0</Notes></Beat><Beat id="8"><Rhythm ref="1"/><Notes>4</Notes></Beat>
<Beat id="9"><Rhythm ref="1"/><Notes>5</Notes></Beat><Beat id="10"><Rhythm ref="3"/><Notes>6</Notes></Beat>
<Beat id="11"><Rhythm ref="3"/><Notes>7</Notes></Beat>
</Beats><Notes>
<Note id="0"><Properties><Property name="String"><String>0</String></Property><Property name="Fret"><Fret>0</Fret></Property></Properties></Note>
<Note id="1"><Properties><Property name="String"><String>0</String></Property><Property name="Fret"><Fret>2</Fret></Property></Properties></Note>
<Note id="2"><Properties><Property name="String"><String>0</String></Property><Property name="Fret"><Fret>4</Fret></Property></Properties></Note>
<Note id="3"><Properties><Property name="String"><String>0</String></Property><Property name="Fret"><Fret>5</Fret></Property></Properties></Note>
<Note id="4"><Properties><Property name="String"><String>1</String></Property><Property name="Fret"><Fret>0</Fret></Property></Properties></Note>
<Note id="5"><Properties><Property name="String"><String>1</String></Property><Property name="Fret"><Fret>2</Fret></Property></Properties></Note>
<Note id="6"><Properties><Property name="String"><String>2</String></Property><Property name="Fret"><Fret>0</Fret></Property></Properties></Note>
<Note id="7"><Properties><Property name="String"><String>2</String></Property><Property name="Fret"><Fret>2</Fret></Property></Properties></Note>
</Notes><Rhythms>
<Rhythm id="0"><NoteValue>Quarter</NoteValue></Rhythm><Rhythm id="1"><NoteValue>Whole</NoteValue></Rhythm>
<Rhythm id="2"><NoteValue>Eighth</NoteValue><PrimaryTuplet num="3" den="2"/></Rhythm>
<Rhythm id="3"><NoteValue>Half</NoteValue><AugmentationDot count="1"/></Rhythm>
</Rhythms></GPIF>"#;
