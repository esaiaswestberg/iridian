use super::*;

/// With the channels, the modes and the rest.
fn fixture(kind: &str, content: &str) -> Import {
    let xml = format!(
        "<FixtureDefinition><Manufacturer>Acme</Manufacturer><Model>Test</Model>
        <Type>{kind}</Type>{content}</FixtureDefinition>"
    );
    convert(xml.as_bytes()).unwrap()
}

/// Made of one channel.
fn channel(group: &str, name: &str, capabilities: &[(&str, &str)]) -> (ChannelSpec, Vec<String>) {
    let step = 256 / capabilities.len().max(1);
    let capabilities = capabilities.iter().enumerate().map(|(i, (preset, text))| {
        let (min, max) = (i * step, i * step + step - 1);
        format!(r#"<Capability Min="{min}" Max="{max}" {preset}>{text}</Capability>"#)
    });
    let capabilities: String = capabilities.collect();
    let import = fixture(
        "Other",
        &format!(
            r#"<Channel Name="{name}"><Group Byte="0">{group}</Group>{capabilities}</Channel>
            <Mode Name="m"><Channel Number="0">{name}</Channel></Mode>"#
        ),
    );
    (import.definition.modes["m"][0].clone(), import.notes)
}

fn values(channel: &ChannelSpec) -> Vec<Option<RangeValue>> {
    channel.ranges.iter().map(|r| r.value.clone()).collect()
}

#[test]
fn a_moving_head_is_converted() {
    let head = convert(include_bytes!("head.qxf")).unwrap();
    assert_eq!(head.path(), "fixtures/qlc/acme/moving-spot-200.ts");
    insta::assert_snapshot!(head.code().unwrap());
}

#[test]
fn heads_become_cells() {
    let mut content = String::new();
    for i in 0..4 {
        content += &format!(
            r#"<Channel Name="Red {i}" Preset="IntensityRed"/>
            <Channel Name="Red {i} fine" Preset="IntensityRedFine"/>"#
        );
    }
    let mut mode = |name: &str, heads: &[&[usize]]| {
        let heads = heads.iter().map(|channels| {
            let channels = channels.iter().map(|c| format!("<Channel>{c}</Channel>"));
            format!("<Head>{}</Head>", channels.collect::<String>())
        });
        let heads: String = heads.collect();
        let names = (0..4).flat_map(|i| [format!("Red {i}"), format!("Red {i} fine")]);
        let channels = names
            .enumerate()
            .map(|(i, name)| format!(r#"<Channel Number="{i}">{name}</Channel>"#));
        let channels: String = channels.collect();
        content += &format!(r#"<Mode Name="{name}">{channels}{heads}</Mode>"#);
    };
    mode("four", &[&[0, 1], &[2, 3], &[4, 5], &[6, 7]]);
    mode("two", &[&[0, 1, 2, 3], &[4, 5]]);
    // Those in all heads are for the whole fixture.
    mode("shared", &[&[0, 1, 2, 3], &[0, 1, 4, 5]]);
    mode("one", &[&[0, 1]]);
    content += r#"<Physical><Dimensions Width="1000" Height="100" Depth="100" Weight="1"/>
        <Layout Width="2" Height="2"/></Physical>"#;
    let import = fixture("LED Bar (Pixels)", &content);
    assert_eq!(import.definition.shape, Shape::Bar);
    let cells = |mode: &str| -> Vec<_> {
        let channels = import.definition.modes[mode].iter();
        channels.step_by(2).map(|c| c.cell).collect()
    };
    assert_eq!(cells("four"), [Some(0), Some(1), Some(2), Some(3)]);
    assert_eq!(cells("two"), [Some(4), Some(4), Some(5), None]);
    assert_eq!(cells("shared"), [None, Some(4), Some(5), None]);
    assert_eq!(cells("one"), [None; 4]);
    let positions = import.definition.cells.as_ref().unwrap().positions();
    assert_eq!(positions.len(), 6);
    assert_eq!(positions[0], [-0.025, 0.0, 0.025]);
    assert_eq!(positions[5], [0.25, 0.0, 0.0]);
    for mode in import.definition.modes.values() {
        for pair in mode.chunks(2) {
            assert_eq!(pair[0].fine.as_ref(), Some(&pair[1].name), "{mode:?}");
        }
    }
}

#[test]
fn strobes_have_a_speed() {
    let text = |name: &str| Some(RangeValue::Name(name.into()));
    let (strobe, notes) = channel(
        "Shutter",
        "Strobe",
        &[("", "No function"), ("", "Strobe slow to fast")],
    );
    assert_eq!(strobe.attribute, Some(AttributePath::Strobe));
    assert_eq!(values(&strobe), [text("open"), span(1.0, 20.0)]);
    assert!(notes.iter().any(|n| n.contains("1 to 20 Hz")), "{notes:?}");
    let (strobe, notes) = channel(
        "Shutter",
        "Strobe",
        &[
            (r#"Preset="ShutterClose""#, "Blackout"),
            (r#"Preset="StrobeFrequency" Res1="10Hz""#, "10 Hz"),
            (r#"Preset="PulseSlowToFast""#, "Pulse"),
            (r#"Preset="ShutterOpen""#, "Open"),
        ],
    );
    let ten = Some(RangeValue::Number(10.0));
    assert_eq!(values(&strobe), [text("closed"), ten, None, text("open")]);
    assert_eq!(
        notes,
        ["Strobe: what `strobe` does not cover, which is Pulse"]
    );
}

#[test]
fn colours_to_choose_from_are_a_wheel_unless_they_can_be_mixed() {
    let colors = r##"<Channel Name="Macro"><Group Byte="0">Colour</Group>
        <Capability Min="0" Max="9">Off</Capability>
        <Capability Min="10" Max="19" Preset="ColorMacro" Res1="#ff0000">Red</Capability>
        <Capability Min="20" Max="29" Preset="ColorMacro" Res1="#00ff00">Green</Capability>
        <Capability Min="30" Max="255" Preset="ColorMacro" Res1="#0000ff">Blue</Capability></Channel>
        <Channel Name="Red" Preset="IntensityRed"/>
        <Mode Name="macro"><Channel Number="0">Macro</Channel></Mode>
        <Mode Name="mix"><Channel Number="0">Macro</Channel><Channel Number="1">Red</Channel></Mode>"##;
    let import = fixture("Color Changer", colors);
    let macros = &import.definition.modes["macro"][0];
    let wheel = AttributePath::Color(ColorChannel::Wheel);
    assert_eq!(macros.attribute, Some(wheel));
    assert_eq!(import.definition.wheels["Macro"].len(), 3);
    let mixed = &import.definition.modes["mix"][0];
    assert_eq!((mixed.attribute, &mixed.wheel), (None, &None));
    assert_eq!(values(mixed).len(), 4);
}

#[test]
fn numbers_can_go_down_or_have_ends() {
    let one = |number| Some(RangeValue::Number(number));
    let (dimmer, _) = channel("Intensity", "Dimmer", &[("", "Dimmer (Bright to dark)")]);
    assert_eq!(dimmer.attribute, Some(AttributePath::Dimmer));
    assert_eq!(values(&dimmer), [span(1.0, 0.0)]);
    let (iris, _) = channel(
        "Beam",
        "Iris",
        &[
            ("", "Open"),
            ("", "From max. diameter to min."),
            ("", "Closed"),
            ("", "Pulse opening from slow to fast"),
        ],
    );
    assert_eq!(values(&iris), [one(1.0), span(1.0, 0.0), one(0.0), None]);
    let (frost, _) = channel(
        "Effect",
        "Frost",
        &[("", "Disable frost"), ("", "Enable frost")],
    );
    assert_eq!(values(&frost), [one(0.0), one(1.0)]);
    let (zoom, _) = channel("Beam", "Zoom", &[("", "Zoom in"), ("", "Zoom out")]);
    assert_eq!(zoom.attribute, None);
}

#[test]
fn machines_blow() {
    let import = fixture(
        "Hazer",
        r#"<Channel Name="Haze output" Preset="IntensityDimmer"/>
        <Channel Name="Fan speed"><Group Byte="0">Speed</Group>
        <Capability Min="0" Max="255">Slow to fast</Capability></Channel>
        <Mode Name="m"><Channel Number="0">Haze output</Channel>
        <Channel Number="1">Fan speed</Channel></Mode>"#,
    );
    let channels = &import.definition.modes["m"];
    let attributes: Vec<_> = channels.iter().map(|c| c.attribute).collect();
    assert_eq!(
        attributes,
        [Some(AttributePath::Fog), Some(AttributePath::Fan)]
    );
}

#[test]
fn what_is_missing_is_said() {
    let import = fixture(
        "Other",
        r#"<Channel Name="Mode"><Group Byte="0">Effect</Group>
        <Capability Min="0" Max="99">A<Alias Mode="m" Channel="Red" With="Blue"/></Capability>
        <Capability Min="100" Max="255">B</Capability></Channel>
        <Mode Name="m"><Channel Number="0">Mode</Channel><Channel Number="2">Lost</Channel></Mode>
        <Mode Name="empty"></Mode>"#,
    );
    let names: Vec<_> = import.definition.modes["m"]
        .iter()
        .map(|c| &*c.name)
        .collect();
    assert_eq!(names, ["Mode", "Unused 2", "Lost"]);
    for note in [
        "Mode: that it changes what other channels do",
        "Lost: what it does, as that is missing",
        "The mode 'empty', as it has no channels",
    ] {
        assert!(import.notes.iter().any(|n| n == note), "{:?}", import.notes);
    }
}

#[test]
fn damaged_files_are_refused() {
    let error = |xml: &str| convert(xml.as_bytes()).unwrap_err().to_string();
    assert!(error("<Workspace/>").contains("it is a 'Workspace'"));
    assert!(error("<FixtureDefinition>").contains("ends too early"));
    assert!(error("hello").contains("damaged"));
    error("<FixtureDefinition/>");
    // Numbers that cannot be.
    error(
        r#"<FixtureDefinition><Mode Name="m"><Channel Number="-5">a</Channel>
        <Channel Number="1e300">a</Channel></Mode></FixtureDefinition>"#,
    );
}
