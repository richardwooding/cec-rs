use crate::code_enum::code_enum;

code_enum! {
    /// A remote-control button: the UI command code carried by
    /// `<User Control Pressed>` (HDMI-CEC 1.4b, table 27; CEC 2.0 adds a few).
    ///
    /// Codes without a named variant still arrive, as [`Key::Other`].
    pub enum Key {
        /// `Select`
        Select = 0x00 => "Select",
        /// `Up`
        Up = 0x01 => "Up",
        /// `Down`
        Down = 0x02 => "Down",
        /// `Left`
        Left = 0x03 => "Left",
        /// `Right`
        Right = 0x04 => "Right",
        /// `RightUp`
        RightUp = 0x05 => "RightUp",
        /// `RightDown`
        RightDown = 0x06 => "RightDown",
        /// `LeftUp`
        LeftUp = 0x07 => "LeftUp",
        /// `LeftDown`
        LeftDown = 0x08 => "LeftDown",
        /// `RootMenu`
        RootMenu = 0x09 => "RootMenu",
        /// `SetupMenu`
        SetupMenu = 0x0a => "SetupMenu",
        /// `ContentsMenu`
        ContentsMenu = 0x0b => "ContentsMenu",
        /// `FavoriteMenu`
        FavoriteMenu = 0x0c => "FavoriteMenu",
        /// `Exit`
        Exit = 0x0d => "Exit",
        /// `MediaTopMenu`
        MediaTopMenu = 0x10 => "MediaTopMenu",
        /// `MediaContextMenu`
        MediaContextMenu = 0x11 => "MediaContextMenu",
        /// `NumberEntryMode`
        NumberEntryMode = 0x1d => "NumberEntryMode",
        /// `Number11`
        Number11 = 0x1e => "Number11",
        /// `Number12`
        Number12 = 0x1f => "Number12",
        /// `0`
        Digit0 = 0x20 => "0",
        /// `1`
        Digit1 = 0x21 => "1",
        /// `2`
        Digit2 = 0x22 => "2",
        /// `3`
        Digit3 = 0x23 => "3",
        /// `4`
        Digit4 = 0x24 => "4",
        /// `5`
        Digit5 = 0x25 => "5",
        /// `6`
        Digit6 = 0x26 => "6",
        /// `7`
        Digit7 = 0x27 => "7",
        /// `8`
        Digit8 = 0x28 => "8",
        /// `9`
        Digit9 = 0x29 => "9",
        /// `Dot`
        Dot = 0x2a => "Dot",
        /// `Enter`
        Enter = 0x2b => "Enter",
        /// `Clear`
        Clear = 0x2c => "Clear",
        /// `NextFavorite`
        NextFavorite = 0x2f => "NextFavorite",
        /// `ChannelUp`
        ChannelUp = 0x30 => "ChannelUp",
        /// `ChannelDown`
        ChannelDown = 0x31 => "ChannelDown",
        /// `PreviousChannel`
        PreviousChannel = 0x32 => "PreviousChannel",
        /// `SoundSelect`
        SoundSelect = 0x33 => "SoundSelect",
        /// `InputSelect`
        InputSelect = 0x34 => "InputSelect",
        /// `DisplayInfo`
        DisplayInfo = 0x35 => "DisplayInfo",
        /// `Help`
        Help = 0x36 => "Help",
        /// `PageUp`
        PageUp = 0x37 => "PageUp",
        /// `PageDown`
        PageDown = 0x38 => "PageDown",
        /// `Power`
        Power = 0x40 => "Power",
        /// `VolumeUp`
        VolumeUp = 0x41 => "VolumeUp",
        /// `VolumeDown`
        VolumeDown = 0x42 => "VolumeDown",
        /// `Mute`
        Mute = 0x43 => "Mute",
        /// `Play`
        Play = 0x44 => "Play",
        /// `Stop`
        Stop = 0x45 => "Stop",
        /// `Pause`
        Pause = 0x46 => "Pause",
        /// `Record`
        Record = 0x47 => "Record",
        /// `Rewind`
        Rewind = 0x48 => "Rewind",
        /// `FastForward`
        FastForward = 0x49 => "FastForward",
        /// `Eject`
        Eject = 0x4a => "Eject",
        /// `Forward` (next)
        Forward = 0x4b => "Forward",
        /// `Backward` (previous)
        Backward = 0x4c => "Backward",
        /// `StopRecord`
        StopRecord = 0x4d => "StopRecord",
        /// `PauseRecord`
        PauseRecord = 0x4e => "PauseRecord",
        /// `Angle`
        Angle = 0x50 => "Angle",
        /// `SubPicture`
        SubPicture = 0x51 => "SubPicture",
        /// `VideoOnDemand`
        VideoOnDemand = 0x52 => "VideoOnDemand",
        /// `EPG`
        Epg = 0x53 => "EPG",
        /// `TimerProgramming`
        TimerProgramming = 0x54 => "TimerProgramming",
        /// `InitialConfig`
        InitialConfig = 0x55 => "InitialConfig",
        /// `SelectBroadcastType`
        SelectBroadcast = 0x56 => "SelectBroadcastType",
        /// `SelectSoundPresentation`
        SelectSoundPres = 0x57 => "SelectSoundPresentation",
        /// `AudioDescription`
        AudioDescription = 0x58 => "AudioDescription",
        /// `Internet`
        Internet = 0x59 => "Internet",
        /// `3DMode`
        ThreeDMode = 0x5a => "3DMode",
        /// `PlayFunction`
        PlayFunction = 0x60 => "PlayFunction",
        /// `PausePlayFunction`
        PausePlay = 0x61 => "PausePlayFunction",
        /// `RecordFunction`
        RecordFunction = 0x62 => "RecordFunction",
        /// `PauseRecordFunction`
        PauseRecordFunc = 0x63 => "PauseRecordFunction",
        /// `StopFunction`
        StopFunction = 0x64 => "StopFunction",
        /// `MuteFunction`
        MuteFunction = 0x65 => "MuteFunction",
        /// `RestoreVolumeFunction`
        RestoreVolume = 0x66 => "RestoreVolumeFunction",
        /// `TuneFunction`
        Tune = 0x67 => "TuneFunction",
        /// `SelectMediaFunction`
        SelectMedia = 0x68 => "SelectMediaFunction",
        /// `SelectAVInputFunction`
        SelectAvInput = 0x69 => "SelectAVInputFunction",
        /// `SelectAudioInputFunction`
        SelectAudioInput = 0x6a => "SelectAudioInputFunction",
        /// `PowerToggleFunction`
        PowerToggle = 0x6b => "PowerToggleFunction",
        /// `PowerOffFunction`
        PowerOff = 0x6c => "PowerOffFunction",
        /// `PowerOnFunction`
        PowerOn = 0x6d => "PowerOnFunction",
        /// `Blue` (F1)
        Blue = 0x71 => "Blue",
        /// `Red` (F2)
        Red = 0x72 => "Red",
        /// `Green` (F3)
        Green = 0x73 => "Green",
        /// `Yellow` (F4)
        Yellow = 0x74 => "Yellow",
        /// `F5`
        F5 = 0x75 => "F5",
        /// `Data`
        Data = 0x76 => "Data",
        /// `Back` (CEC 2.0 "Return")
        Back = 0x91 => "Back",
    }
}

impl Key {
    /// libcec's name for 0x10, the same key as [`Key::MediaTopMenu`] (it
    /// displays as `MediaTopMenu`). A Toshiba TV sends its Top Menu button
    /// as a vendor command, which arrives as this key (see "TV brands" in
    /// the README).
    pub const TOP_MENU: Key = Key::MediaTopMenu;
    /// libcec's name for 0x11, the same key as [`Key::MediaContextMenu`]
    /// (it displays as `MediaContextMenu`). A Toshiba TV sends its DVD Menu
    /// button as a vendor command, which arrives as this key.
    pub const DVD_MENU: Key = Key::MediaContextMenu;
}
