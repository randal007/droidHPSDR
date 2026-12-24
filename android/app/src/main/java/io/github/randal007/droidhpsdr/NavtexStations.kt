// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/**
 * NAVTEX's stations. 518, 490 and 4209.5 kHz: from the World NAVTEX Database 16.9 (13 October 2026) by Alan Gale, G4TMV, https://www.ndblist.info,
 * where some positions were mended after the ITU's list (GMDSS.1/Circ.21), against which all were compared; western Canada also with the Canadian Coast Guard's
 * Radio Aids to Marine Navigation 2026. HF: his NBDP database 1.4 (February 2024), the US National Weather Service's page for the US Coast Guard's, and the
 * coast stations of OpenX6100's app. For listening, not for navigation: stations come and go, change their times and are off for repairs.
 */
internal object NavtexStations {
    /** kHz | letter (B1) | name | country | latitude | longitude | range, nautical miles | NAVAREA | language | off: not on the air, ?: not known | callsign |
     *  times (UTC), where they aren't the letter's | what's sent when */
    const val NAVTEX = """
490|A|Malin Head Coast Guard|Ireland|55.363|-7.340|400|1|EE||EJM
490|B|Oostende|Belgium|51.182|2.808|150|1|DD||OST
490|C|Portpatrick|Scotland|54.844|-5.125|270|1|EE||GPK
490|E|Saudanes|Iceland|66.186|-18.952|450|1|IS||TFA
490|I|Niton|England|50.586|-1.255|270|1|EE||GNI
490|K|Grindavik|Iceland|63.833|-22.451|450|1|IS||TFA
490|L|Pinneberg|Germany|53.675|9.808|400|1|GG||DDH49
490|T|Niton|England|50.586|-1.255|270|1|FF||GNI
490|U|Cullercoats|England|55.075|-1.463|270|1|EE||GCC
490|A|Las Palmas|Canary Islands|28.433|-16.336|400|2|SS||EAL
490|E|CROSS Corsen|France|48.476|-5.053|300|2|FF||FRC
490|G|Penalva (CENCOMAR)|Portugal|38.603|-9.030|300|2|PP||CTV-251
490|J|São Miguel (CENCOMARACORES)|Azores|37.808|-25.553|300|2|PP||CTH
490|M|Dakar|Senegal|14.771|-17.340|250|2|FF|off|6VA
490|M|Porto Santo (CENCOMAMADEIRA)|Madeira|33.095|-16.336|300|2|PP||CTQ
490|P|São Vicente Radio|Cape Verde|16.854|-25.002|250|2|PP||D4A
490|T|Tarifa|Spain|36.042|-5.556|400|2|SS||EAC
490|W|Coruna|Spain|43.367|-8.452|400|2|SS||EAR
490|A|Samsun|Turkey|41.383|36.183|300|3|TT||TAF
490|B|Istanbul|Turkey|41.067|28.950|300|3|TT||TAH
490|C|Izmir|Turkey|38.267|26.267|300|3|TT||TAN
490|D|Antalya|Turkey|36.150|30.433|300|3|TT||TAL
490|E|Mondolfo|Italy|43.742|13.139|320|3|IT||IQM
490|F|Split (Hvar)|Croatia|43.176|16.423|150|3|SC||9AS
490|G|Poti|Georgia|42.133|41.667|350|3|GE||4LR
490|I|La Maddelana|Sardinia|41.220|9.393|320|3|IT||ICH
490|J|Fereydoon Kenar|Iran|36.700|52.550|250|3|PE
490|K|Ain Taya Radio|Algeria|36.804|3.260|250|3|FF||7TA
490|L|Constanta|Romania|44.100|28.617|250|3|RO||YQI
490|M|Valencia (Cabo de la Nao)|Spain|38.718|0.176|220|3|SS||EAV
490|M|Baku (Chilov)|Azerbaijan|40.327|50.612|200|3|AZ||UBJ
490|N|Piombino|Italy|42.917|10.533|320|3|IT||IGS
490|O|Taganrog|Russia|47.141|38.328|250|3|EE||UWT
490|P|Kerkyra|Greece|39.607|19.891|400|3|GK||SVK
490|Q|Irákleio (Crete)|Greece|35.322|25.749|400|3|GK||SVH
490|R|Limnos|Greece|39.907|25.181|400|3|GK||SVL
490|S|CROSS La Garde|France|43.104|5.992|250|3|FF||FRL
490|U|Berdyansk|Ukraine|46.636|36.762|120|3|EE||UKW
490|W|Sellia Marina|Italy|38.870|16.718|320|3|IT||ICI
490|X|Odesa|Ukraine|46.377|30.747|280|3|EE||UTT
490|D|Moise Coast Guard|Canada|50.196|-66.112|300|4|FF||VCK
490|J|Port Caledonia Coast Guard|Canada|46.186|-59.896|300|4|FF||VCO
490|K|Santa Marta|Colombia|11.056|-74.218|300|4|SS||HJW
490|S|Iqaluit Coast Guard|Canada|63.730|-68.545|150|4|FF||VFF
490|V|Chebogue Coast Guard|Canada|43.744|-66.122|300|4|FF||VAR-9|0335 0735 1135 1535 1935 2335
490|A|La Paloma|Uruguay|-34.667|-54.150|280|6|SS|off|CWM27
490|A|Ushuaia|Argentina|-54.800|-68.300|280|6|SS||L3K
490|B|Río Gallegos|Argentina|-51.617|-69.200|280|6|SS||L3D
490|C|Comodoro Rivadavia|Argentina|-45.842|-67.473|280|6|SS||L2W
490|D|Bahia Blanca|Argentina|-38.867|-62.100|280|6|SS||L2I
490|E|Mar del Plata|Argentina|-38.050|-57.533|280|6|SS||L2P
490|F|Buenos Aires|Argentina|-35.483|-57.167|280|6|SS||L2B
490|M|Mahé|Seychelles|-4.655|55.473|250|8|CR||S7Q
490|Q|Yangon|Myanmar|16.710|96.288|200|8|BU
490|R|Myeik|Myanmar|12.426|98.600|200|8|BU
490|D|Bushehr|Iran|28.983|50.817|300|9|PE||EQM
490|I|Bandar-e-Shahid Rajai|Iran|27.100|56.050|300|9|PE||EQI
490|W|Um Qaşr|Iraq|30.032|47.948|200|9|EE
490|A|Pyongyang|North Korea|38.993|125.716|200|11|KO||HMZ
490|B|Hamhung|North Korea|39.833|127.684|200|11|KO||HMH
490|F|Da Nang|Vietnam|16.055|108.157|400|11|VV||XVT
490|J|Chukpyon|South Korea|37.057|129.428|200|11|KO||HL
490|K|Pyonsan (Byeonsan)|South Korea|35.597|126.486|200|11|KO||HL
490|M|Hai Phong|Vietnam|20.849|106.689|400|11|VV
490|O|Donsak|Thailand|9.315|99.704|400|11|TH
490|S|Phetchaburi|Thailand|13.024|100.020|200|11|TH
490|V|Vung Tau|Vietnam|10.395|107.145|400|11|VV||XVR
490|X|Yenliaoken|Taiwan|23.900|121.600|350|11|CC||XSY
490|A|Ayora|Galapagos|-0.717|-90.327|400|12|SS|off|HCY
490|C|Buenaventura|Colombia|3.903|-77.063|300|12|SS
490|G|Antofagasta|Chile|-23.491|-70.423|400|15|SS||CBA
490|H|Valparaíso (Playa Ancha)|Chile|-32.806|-71.487|300|15|SS||CBV
490|I|Talcahuano|Chile|-36.629|-73.117|400|15|SS||CBT
490|J|Puerto Montt|Chile|-41.784|-73.879|400|15|SS||CBP
490|K|Punta Arenas (Magallenes)|Chile|-52.928|-70.890|400|15|SS||CBM
490|L|Isla de Pascua|Easter Island|-27.147|-109.377|400|15|SS|off|CBY
518|D|Tórshavn|Faroes|62.014|-6.791|250|1|EE||OXJ
518|E|Niton|England|50.586|-1.255|270|1|EE||GNI
518|F|Tallinn|Estonia|59.464|24.357|250|1|EE||ESA
518|G|Cullercoats|England|55.075|-1.463|270|1|EE||GCC
518|H|Bjuröklubb|Sweden|64.462|21.591|300|1|EE||SDJ
518|I|Grimeton|Sweden|57.105|12.389|300|1|EE||SDJ
518|J|Gislövshammar|Sweden|55.490|14.315|300|1|EE||SDJ
518|K|Niton|England|50.586|-1.255|270|1|EE||GNI
518|L|Rogaland Radio|Norway|58.649|5.610|450|1|EE||LGQ
518|M|Jeløya|Norway|59.435|10.591|450|1|EE||LGT
518|N|Orlandet Radio|Norway|63.662|9.547|450|1|EE||LFO
518|O|Portpatrick|Scotland|54.844|-5.125|270|1|EE||GPK
518|P|Netherlands Coastguard|Netherlands|52.918|4.739|250|1|EE||PBK
518|Q|Malin Head Coast Guard|Ireland|55.363|-7.340|400|1|EE||EJM
518|R|Saudanes|Iceland|66.186|-18.952|450|1|EE||TFA
518|S|Pinneberg|Germany|53.675|9.808|400|1|EE||DDH51
518|T|Oostende|Belgium|51.182|2.808|150|1|EE||OST
518|V|Oostende (Thames)|Belgium|51.182|2.808|150|1|EE||OST
518|W|Valentia Coast Guard|Ireland|51.933|-10.350|400|1|EE||EJK
518|X|Grindavik|Iceland|63.833|-22.451|450|1|EE||TFA
518|A|CROSS Corsen|France|48.476|-5.053|300|2|EE||FRC
518|C|Dakar|Senegal|14.771|-17.340|250|2|EE|off|6VA
518|D|Coruna|Spain|43.367|-8.452|400|2|EE||EAR
518|F|São Miguel (CENCOMARACORES)|Azores|37.808|-25.553|300|2|EE||CTH
518|G|Tarifa|Spain|36.042|-5.556|400|2|EE||EAC
518|I|Las Palmas|Canary Islands|28.433|-16.336|400|2|EE||EAL
518|P|Porto Santo (CENCOMAMADEIRA)|Madeira|33.095|-16.340|300|2|EE||CTQ
518|R|Penalva (CENCOMAR)|Portugal|38.603|-9.030|300|2|EE||CTV-251
518|U|São Vicente Radio|Cape Verde|16.854|-25.002|250|2|EE|off|D4A
518|A|Novorossiysk|Russia|44.600|37.967|300|3|EE||UFN
518|B|Ain Taya Radio|Algeria|36.804|3.260|200|3|EE||7TA
518|C|Odesa|Ukraine|46.377|30.747|280|3|EE||UTT
518|D|Istanbul|Turkey|41.067|28.950|300|3|EE||TAH
518|E|Samsun|Turkey|41.383|36.183|300|3|EE||TAF
518|F|Antalya|Turkey|36.150|30.433|300|3|EE||TAL
518|G|Berdyansk|Ukraine|46.636|36.762|250|3|EE||UKW
518|G|Fereydoon Kenar|Iran|36.700|52.550|250|3|EE
518|H|Irákleio (Crete)|Greece|35.322|25.749|400|3|EE||SVH
518|I|Izmir|Turkey|38.267|26.267|300|3|EE||TAN
518|J|Varna|Bulgaria|43.067|27.787|350|3|EE||LZW
518|K|Kerkyra|Greece|39.607|19.891|400|3|EE||SVK
518|L|Limnos|Greece|39.907|25.181|400|3|EE||SVL
518|M|Cyprus|Cyprus|34.738|32.659|220|3|EE||5BA
518|N|Alexandria|Egypt|31.200|29.867|350|3|EE||SUH
518|O|Malta|Malta|35.838|14.490|400|3|EE||9HD
518|P|Haifa|Israel|32.915|35.118|200|3|EE||4XO
518|Q|Split (Hvar)|Croatia|43.176|16.421|150|3|EE||9AS
518|R|La Maddalena|Sardinia|41.220|9.393|320|3|EE||ICH
518|R|Baku (Chilov)|Azerbaijan|40.327|50.612|200|3|EE||UBJ
518|U|Mondolfo|Italy|43.742|13.139|320|3|EE||IQM
518|V|Sellia Marina|Italy|38.870|16.718|320|3|EE||ICI
518|W|CROSS La Garde|France|43.104|5.992|250|3|EE||FRL
518|W|Astrakhan|Russia|45.783|47.550|250|3|EE||UJB
518|X|Valencia (Cabo de la Nao)|Spain|38.718|0.176|300|3|EE||EAV
518|A|Miami, FL|USA|25.623|-80.389|240|4|EE||NMA
518|B|Bermuda Harbour|Bermuda|32.351|-64.658|280|4|EE||ZBR
518|C|Moisie Coast Guard|Canada|50.196|-66.112|300|4|EE||VCK
518|C|Santa Marta|Colombia|11.056|-74.218|300|4|EE||HJW
518|E|Charleston, SC|USA|32.844|-79.950|200|4|EE||NME
518|F|Boston, MA|USA|41.714|-70.504|200|4|EE||NMF
518|G|New Orleans, LA|USA|29.885|-89.945|200|4|EE||NMG
518|H|Curacao|Curaçao|12.172|-68.864|250|4|EE||PJC
518|M|Simiutaq (Cape Farewell area)|Greenland|60.683|-46.583|300|4|EE||OXF
518|N|CAMSLANT Portsmouth, VA|USA|36.729|-76.010|280|4|EE||NMN
518|O|Robin Hood Bay Coast Guard|Canada|47.611|-52.670|300|4|EE||VON
518|Q|Port Caledonia Coast Guard|Canada|46.186|-59.896|300|4|EE||VCO
518|R|Isabella - San Juan, PR|Puerto Rico|18.467|-67.072|200|4|EE||NMR
518|T|Iqaluit Coast Guard|Canada|63.730|-68.545|150|4|EE||VFF
518|U|Chebogue Coast Guard|Canada|43.744|-66.122|300|4|EE||VAR-9
518|W|Nuuk (Kook Island)|Greenland|64.067|-52.017|400|4|EE||OXI
518|X|Cartwright Coast Guard|Canada|53.709|-57.023|300|4|EE||VOK
518|A|La Paloma|Uruguay|-34.667|-54.150|280|6|EE|off|CWM27
518|M|Ushuaia|Argentina|-54.800|-68.300|280|6|EE||L3K
518|N|Río Gallegos|Argentina|-51.617|-69.200|280|6|EE||L3D
518|O|Comodoro Rivadavia|Argentina|-45.842|-67.473|280|6|EE||L2W
518|P|Bahia Blanca|Argentina|-38.867|-62.100|280|6|EE||L2I
518|Q|Mar del Plata|Argentina|-38.050|-57.533|280|6|EE||L2P
518|R|Buenos Aires|Argentina|-35.483|-57.167|280|6|EE||L2B
518|B|Walvis Bay|Namibia|-23.050|14.617|380|7|EE|off|V5W
518|C|Cape Town|South Africa|-33.668|18.718|500|7|EE||ZSC
518|I|Port Elizabeth|South Africa|-34.037|25.556|500|7|EE||ZSQ
518|O|Durban|South Africa|-29.806|30.816|250|7|EE||ZSD
518|U|Cape Columbine|South Africa|-32.817|17.850|250|7|EE||ZSM
518|C|Mauritius Radio (Cassis)|Mauritius|-20.168|57.478|400|8|EE||3BM
518|G|Myeik|Myanmar|12.426|98.600|200|8|EE
518|H|Veraval (Gujarat)|India|20.910|70.383|250|8|EE
518|I|Kyaukpyu|Myanmar|19.283|93.525|200|8|EE
518|J|Vengrula (Maharashtra)|India|15.853|73.617|250|8|EE||VUU
518|L|Muttam Point (Tamil Nadu)|India|8.123|77.318|250|8|EE
518|O|Porto Novo (Tamil Nadu)|India|11.503|79.770|250|8|EE
518|Q|Vakalpudi (Andhra Pradesh)|India|17.013|82.285|250|8|EE
518|S|Balasore (Orissa)|India|21.487|86.917|250|8|EE
518|T|Mahé|Seychelles|-4.655|55.473|250|8|EE||S7Q
518|V|Keating Point (Andaman)|India|9.250|92.767|250|8|EE||VWP
518|A|Bushehr|Iran|28.983|50.817|300|9|EE||EQM
518|B|Hamala|Bahrain|26.159|50.472|300|9|EE||A9M
518|F|Bandar-e-Shahid Rajai|Iran|27.100|56.050|300|9|EE||EQI
518|G|Dammam|Saudi Arabia|26.433|50.100|390|9|EE|off|HZG
518|H|Jeddah|Saudi Arabia|20.653|39.543|390|9|EE||HZH
518|M|Wattayah/Muscat|Oman|23.613|58.504|270|9|EE|off|A4M
518|P|Karachi|Pakistan|24.880|67.166|400|9|EE|off|ASK
518|V|Kosseir (Al Qusayr)|Egypt|26.100|34.283|350|9|EE||SUK
518|X|Ismailia|Egypt|30.467|32.367|400|9|EE||SUZ
518|A|Jayapura|Indonesia|-2.519|140.722|300|11|EE||PNK
518|B|Ambon|Indonesia|-3.695|128.198|300|11|EE||PKE
518|C|Singapore|Singapore|1.344|103.972|400|11|EE||9VG
518|D|Makassar|Indonesia|-5.082|119.497|300|11|EE||PKF
518|D|Pyongyang|North Korea|38.993|125.716|200|11|EE||HMZ
518|E|Jakarta|Indonesia|-6.119|106.863|300|11|EE||PKX
518|E|Hamhung|North Korea|39.833|127.684|200|11|EE||HMH
518|F|Phetchaburi|Thailand|13.024|100.020|400|11|EE||HSA
518|G|Naha|Japan|26.091|127.669|400|11|EE||JNB
518|H|Moji|Japan|34.015|130.935|400|11|EE||JNR
518|I|Puerto Princesa|Philippines|9.739|118.733|320|11|EE||DVS
518|I|Yokohama|Japan|35.242|139.921|400|11|EE||JGC
518|J|Manila|Philippines|14.556|121.065|320|11|EE||DZS
518|J|Otaru|Japan|43.325|140.447|400|11|EE||JNL
518|K|Da Nang|Vietnam|16.055|108.157|400|11|EE||XVT
518|K|Kushiro|Japan|42.956|144.389|400|11|EE||JNX
518|L|Hong Kong|China|22.209|114.251|250|11|EE||VRX
518|M|Sanya|China|18.291|109.363|250|11|EE||XSI
518|N|Guangzhou|China|23.159|113.513|250|11|EE||XSQ
518|O|Fuzhou|China|25.999|119.442|250|11|EE||XSL
518|P|Keelung|Taiwan|25.133|121.750|350|11|EE||XSX|0630 1430 2230
518|P|Linyuan|Taiwan|22.483|120.417|350|11|EE||XSW|0230 1030 1830
518|Q|Shanghai|China|31.113|121.546|250|11|EE||XSG
518|R|Dalian|China|38.845|121.518|250|11|EE||XSZ
518|S|Sandakan|Malaysia|5.897|118.004|350|11|EE||9WH21
518|S|Tianjin|China|39.033|117.433|250|11|EE||XSV
518|T|Miri (Sarawak)|Malaysia|4.440|114.026|350|11|EE||9WW21
518|U|Penang|Malaysia|5.426|100.407|350|11|EE||9MG
518|V|Guam|Guam|13.477|144.835|100|11|EE|off|NRV
518|V|Chukpyon|South Korea|37.057|129.428|200|11|EE||HL
518|W|Pyonsan (Byeonsan)|South Korea|35.597|126.486|200|11|KO||HL
518|W|Donsak|Thailand|9.315|99.704|400|11|EE
518|X|Ho Chi Minh|Vietnam|10.395|107.144|400|11|EE||XVS
518|C|Point Reyes (San Francisco)|USA|37.925|-122.731|350|12|EE||NMC
518|D|Digby Island|Canada|54.301|-130.403|300|12|EE||VAJ||weather 0030 0430 1230 1630, warnings 0830 2030
518|H|Amphitrite Point|Canada|48.921|-125.540|300|12|EE||XLK835||warnings 0110 1310, weather 0510 0910 1710 2110
518|J|Kodiak (east)|Alaska|57.777|-152.529|200|12|EE||NOJ
518|L|Ayora|Galapagos|-0.717|-90.327|400|12|EE|off|HCY
518|M|Guayaquil|Ecuador|-2.283|-79.867|300|12|EE|off|HCG
518|O|Honolulu, HI|Hawaii|21.435|-158.144|350|12|EE|off|NMO
518|O|Buenaventura|Colombia|3.903|-77.063|300|12|EE
518|Q|Cambria (Long Beach)|USA|35.519|-121.060|350|12|EE||NMQ
518|W|Astoria, OR|USA|46.207|-123.956|216|12|EE||NMW
518|X|Kodiak (west)|Alaska|57.777|-152.529|200|12|EE||NOJ
518|A|Vladivostok|Russia|43.383|131.900|280|13|EE||UIK
518|B|Kholmsk|Russia|47.033|142.050|300|13|EE||UFO
518|C|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|280|13|EE||UBA2
518|D|Magadan|Russia|59.683|150.150|120|13|EE||UIB
518|G|Okhotsk|Russia|59.367|143.200|300|13|EE||UCV2
518|A|Antofagasta|Chile|-23.491|-70.423|400|15|EE||CBA
518|B|Valparaíso (Playa Ancha)|Chile|-32.806|-71.487|300|15|EE||CBV
518|C|Talcahuano|Chile|-36.629|-73.117|400|15|EE||CBT
518|D|Puerto Montt|Chile|-41.784|-73.879|400|15|EE||CBP
518|E|Punta Arenas (Magallenes)|Chile|-52.928|-70.890|400|15|EE||CBM
518|F|Isla de Pascua|Easter Island|-27.148|-109.377|400|15|EE|off|CBY
518|S|Paita|Peru|-5.100|-81.117|400|16|EE||OBY2
518|U|Callao|Peru|-12.030|-77.130|400|16|EE||OBC3
518|W|Mollendo|Peru|-17.032|-72.032|400|16|EE||OBF4
518|I|Upernavik (Disko Island)|Greenland|72.783|-56.150|300|18|EE||OYN
518|A|Svalbard Radio|Svalbard|78.057|13.610|450|19|EE||LGS
518|B|Bodø Radio|Norway|67.269|14.423|450|19|EE||LGP
518|C|Vardø Radio|Norway|70.371|31.097|450|19|EE||LGV
518|K|Murmansk|Russia|68.767|32.967|300|20|EE||UHS
518|L|Arkhangelsk|Russia|64.850|40.283|300|20|EE||UGE
518|M|Sabetta|Russia|71.285|72.029|250|20|EE
518|Q|Tiksi|Russia|71.633|128.833|300|21|EE||UAL
4209.5|M|Istanbul|Turkey|41.067|28.950|400|3|TT||TAH
4209.5|S|Irákleio|Greece|35.322|25.749|400|3|GK||SVH
4209.5|X|Ismailia|Egypt|30.467|32.367|400|9|EE||SUZ|0750 1150
4209.5|C|Nha Trang|Vietnam|12.222|109.180|500|11|EE||XVN
4209.5|G|Guangzhou|China|23.159|113.513|500|11|CC||XSQ
4209.5|M|Hai Phong|Vietnam|20.849|106.689|400|11|EE||XVG
4209.5|P|Keelung|Taiwan|25.133|121.750|540|11|EE|?|XSX|0230 1030 1830
4209.5|P|Linyuan|Taiwan|22.483|120.417|540|11|EE|?||0630 1430 2230
4209.5|Q|Shanghai|China|31.113|121.546|500|11|CC||XSG
4209.5|S|Tianjin|China|39.040|117.449|500|11|EE||XSV
4209.5|V|Guam|Guam|13.477|144.835|230|11|EE||NRV
4209.5|V|Keelung|Taiwan|25.133|121.750|540|11|CC|?|XSX
4209.5|X|Linyuan|Taiwan|22.483|120.417|540|11|CC|?
4209.5|G|Svalbard|Svalbard|78.057|13.610|450|19|NO|off|LGS
"""
    /** kHz (halfway between the tones) | callsign | name | country | latitude | longitude | NAVAREA | times (UTC), where known */
    const val HF = """
4210|EQI|Bandar Abbas|Iran|27.200|57.283|9|1430 1830
4210|L2E|Buenos Aires|Argentina|-34.450|-58.583|6|0030 0300 1000 1400 1530 1900 2100
4210|L2Z|Comodoro Rivadavia|Argentina|-45.850|-67.417|6|0530 2300
4210|LGV|Vardø - Hammerfest|Norway|70.717|23.792|19|0645 1115 1845 2315
4210|SUZ|Serapeum (Ismailia)|Egypt|30.467|32.367|9|0630
4212.5|XSV|Tianjin|China|39.033|117.433|11|1200 1600 2000
4219|XSQ|Guangzhou|China|23.159|113.513|11|1520 2220
4247|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
4255|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
4268|PWZ|Rio de Janeiro|Brazil|-22.933|-43.333|5
4283|XSV|Tianjin|China|39.033|117.433|11
4323|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
4345|UFM|Nevelsk|Russia|46.670|141.850|13
4560|TAH|Istanbul Radio Telex|Türkiye|41.067|28.950|3|0800 2000
6314|NMF|Boston|USA|41.650|-70.550|4|0140
6314|SUZ|Serapeum (Ismailia)|Egypt|30.467|32.367|9|1030
6322.5|UDK|Murmansk|Russia|68.767|32.967|20
6323|UFM|Nevelsk|Russia|46.670|141.850|13
6324.5|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
6326|XSG|Shanghai|China|31.113|121.546|11|0250 0650 0850 1350 2350
6333.5|XSZ|Dalian|China|38.845|121.518|11
6334.5|UFM|Nevelsk|Russia|46.670|141.850|13
6360.5|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
6405|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
6425|LGI|Hammerfest|Norway|70.717|23.792|19
6450|PWZ|Rio de Janeiro|Brazil|-22.933|-43.333|5|0230 0400 0600 1430 1845 2130
6477.5|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
8416.5|EQI|Bandar Abbas|Iran|27.200|57.283|9|0530 1230
8416.5|L2E|Buenos Aires|Argentina|-34.450|-58.583|6|0030 0300 1000 1400 1530 1900 2100
8416.5|L2Z|Comodoro Rivadavia|Argentina|-45.850|-67.417|6|0530 1300 1830 2300
8416.5|LGV|Vardø - Hammerfest|Norway|70.717|23.792|19|0630 1100 1830 2300
8416.5|NMC|Point Reyes|USA|37.925|-122.731|12|0015 1730
8416.5|NMF|Boston|USA|41.650|-70.550|4|0140 1630
8416.5|NMO|Honolulu|Hawaii|21.435|-158.144|12|0130 0730 1330 2030
8416.5|OBY2|Paita|Peru|-5.083|-81.117|16|2000
8416.5|SUZ|Serapeum (Ismailia)|Egypt|30.467|32.367|9|1430
8416.5|UAT|Moscow Radio|Russia|55.850|38.233|20|1915
8416.5|VFF|Iqaluit Coast Guard|Canada|63.728|-68.550|17|0330 1530
8417.5|XSV|Tianjin|China|39.033|117.433|11|0500 0700 1200 1600 2000 2300
8424|SVU4|Olympia Radio|Greece|37.600|21.483|3|0930 2130
8424|UDK|Murmansk|Russia|68.767|32.967|20
8425.5|XSG|Shanghai|China|31.113|121.546|11|0250 0650 0850 1350 2350
8427|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
8431|TAF|Istanbul Radio Telex|Türkiye|41.067|28.950|3|0800 2000
8446|UFM|Nevelsk|Russia|46.670|141.850|13
8451|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
8515|UFL|Vladivostok|Russia|43.383|131.900|13
8582|PWZ|Rio de Janeiro|Brazil|-22.933|-43.333|5|0230 0400 0600 1430 1845 2130
8600|XSV|Tianjin|China|39.033|117.433|11
8642|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
8694|XSZ|Dalian|China|38.845|121.518|11
12579|EQI|Bandar Abbas|Iran|27.200|57.283|9|0830 1030
12579|L2E|Buenos Aires|Argentina|-34.450|-58.583|6|0030 0300 1000 1400 1530 1900 2100
12579|L2Z|Comodoro Rivadavia|Argentina|-45.850|-67.417|6|0530 1300 1830 2300
12579|NMF|Boston|USA|41.650|-70.550|4|0140 1630
12579|NMO|Honolulu|Hawaii|21.435|-158.144|12|0130 0730 1330 2030
12579|NRV|Guam|Guam|13.483|144.833|11|0230 0500 0900 1500 1900 2315
12579|UAT|Moscow Radio|Russia|55.850|38.233|20|0715
12581.5|XSV|Tianjin|China|39.033|117.433|11|0500 0700 1200 1600 2000 2300
12585.5|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
12586|UDK|Murmansk|Russia|68.767|32.967|20
12603|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
12637.5|XSG|Shanghai|China|31.113|121.546|11|0250 0650 0850 1350 2350
12654|TAL|Istanbul Radio Telex|Türkiye|41.067|28.950|3|0800 2000
12684.5|UFM|Nevelsk|Russia|46.670|141.850|13
12695.5|KFS|Point Reyes (KFS, Saturdays)|USA|37.933|-122.733|12
12711|PWZ|Rio de Janeiro|Brazil|-22.933|-43.333|5|0230 0400 0600 1430 1845 2130
12808.5|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
12955|UFL|Vladivostok|Russia|43.383|131.900|13
12969|XSV|Tianjin|China|39.033|117.433|11
16806.5|L2E|Buenos Aires|Argentina|-34.450|-58.583|6|0030 1400 1530 1900 2100
16806.5|NMC|Point Reyes|USA|37.925|-122.731|12|0015 1730
16806.5|NMF|Boston|USA|41.650|-70.550|4|1630
16806.5|NRV|Guam|Guam|13.483|144.833|11|0230 0500 0900 1500 1900 2315
16830.5|SVO|Olympia Radio|Greece|37.600|21.483|3
16886|TAL|Istanbul Radio Telex|Türkiye|41.067|28.950|3|0700 1600
16898.5|XSG|Shanghai|China|31.113|121.546|11|0250 0650 0850 1350 2350
16976|PWZ|Rio de Janeiro|Brazil|-22.933|-43.333|5|0230 0400 0600 1430 1845 2130
17016.8|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
17045|UFH|Petropavlovsk-Kamchatskiy|Russia|53.250|158.417|13
19680.5|L2Z|Comodoro Rivadavia|Argentina|-45.850|-67.417|6|1300 1830
22376|NMO|Honolulu|Hawaii|21.435|-158.144|12|0130 2030
22376|NRV|Guam|Guam|13.483|144.833|11|0230 0500 0900 1500 1900 2315
22477.5|KPH|Point Reyes (KPH, Saturdays)|USA|37.933|-122.733|12
"""
}
